import json
import tempfile
import unittest
from argparse import Namespace
from pathlib import Path

from signature_corpus import classify, receipt_fields, run, selection, sha256


class SignatureCorpusTests(unittest.TestCase):
    def test_valid_bundle_rejects_wrong_cli_bytes_before_creating_output(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            plan, bundle, binary, other, catalog, output = (
                root / name for name in ('plan.json', 'bundle.json', 'cli', 'other', 'catalog.json', 'out')
            )
            plan.write_text(json.dumps({'schema': 'svm-signature-corpus/v1', 'cases': [
                {'signature': 'abc', 'slot': 432000, 'epoch': 1},
            ]}))
            binary.write_bytes(b'candidate coordinator bytes')
            other.write_bytes(b'different bytes listed elsewhere in the bundle')
            catalog.write_text('{}')
            bundle.write_text(json.dumps({'binary': binary.name, 'catalog': catalog.name, 'files': [
                {'path': path.name, 'sha256': sha256(path)} for path in (binary, other, catalog)
            ]}))
            args = Namespace(plan=plan, bundle=bundle, cli=other, output=output, plan_sha256=sha256(plan),
                             bundle_sha256=sha256(bundle), timeout=1, max_requests=1, seed_cache=None,
                             registry=None, registry_sha256=None)
            with self.assertRaisesRegex(ValueError, 'CLI binary digest does not match bundle'):
                run(args)
            self.assertFalse(output.exists())

    def test_selection_deduplicates_and_counts_epochs_from_slots(self):
        with tempfile.TemporaryDirectory() as root:
            epochs, retained = (Path(root) / name for name in ('epochs.csv', 'retained.csv'))
            epochs.write_text('signature,slot,chain_status\nabc,432000,success\ndef,864000,success\n')
            retained.write_text('signature,slot\nabc,432000\nghi,431999\n')
            self.assertEqual(selection([epochs, retained], (1, 2)), [
                {'signature': 'ghi', 'slot': 431999, 'epoch': 0},
                {'signature': 'abc', 'slot': 432000, 'epoch': 1},
                {'signature': 'def', 'slot': 864000, 'epoch': 2},
            ])
            with self.assertRaisesRegex(ValueError, 'missing epochs'):
                selection([epochs, retained], (1, 3))
            retained.write_text('signature,slot\nabc,432001\n')
            with self.assertRaisesRegex(ValueError, 'conflicting slots'):
                selection([epochs, retained], (1, 2))

    def test_outcomes_do_not_turn_warned_or_unexecuted_cases_into_passes(self):
        check = {'status': 'PASS', 'metadataDivergences': [], 'metadataPolicy': 'STRICT'}
        completed = {'outcome': 'COMPLETED', 'verification': check, 'controlVerification': check,
                     'currentStateFallback': False}
        self.assertEqual(classify(completed), 'VERIFIED')
        self.assertEqual(classify(dict(completed, controlVerification=dict(check, metadataDivergences=['CU']))),
                         'NOT_VERIFIABLE')
        self.assertEqual(classify(dict(completed, verification={'status': 'MISMATCH'})), 'MISMATCH')
        self.assertEqual(classify(dict(completed, verification=None)), 'NOT_VERIFIABLE')
        self.assertEqual(classify(dict(completed, currentStateFallback=True)), 'HARNESS_ERROR')
        self.assertEqual(classify({'outcome': 'UNSUPPORTED', 'error': {'code': 'SOURCE_UNAVAILABLE'}}),
                         'IMPOSSIBLE')
        self.assertEqual(classify({'outcome': 'MISMATCH', 'error': {'code': 'MISMATCH'}}), 'MISMATCH')
        self.assertEqual(classify({'outcome': 'COMPLETED', 'verification': check}), 'HARNESS_ERROR')

    def test_receipt_rows_keep_review_and_input_evidence_separate_from_verification(self):
        check = {'status': 'PASS', 'metadataDivergences': []}
        runtime = {'review': 'UNREVIEWED', 'advisoryMissingInputs': ['feature snapshot']}
        completed = {'outcome': 'COMPLETED', 'verification': check, 'controlVerification': check,
                     'currentStateFallback': False, 'runtimeAssessment': runtime,
                     'runtimeSelection': {'uncataloguedActiveFeatureIds': ['unknown-feature'], 'missingInputs': []}}
        report = receipt_fields(completed)
        self.assertEqual(report['category'], 'VERIFIED')
        self.assertEqual(report['runtimeAssessment'], runtime)
        self.assertEqual(report['uncataloguedActiveFeatureIds'], ['unknown-feature'])
        self.assertEqual(report['runtimeSelectionMissingInputs'], [])
        blocking = {'slot': 1, 'pubkey': 'exact-account'}
        refused = receipt_fields({'outcome': 'UNSUPPORTED', 'error': {'code': 'UNSUPPORTED_HISTORICAL_ACCOUNT'},
                                  'runtimeAssessment': {**runtime, 'blockingInput': blocking}})
        self.assertEqual(refused['category'], 'IMPOSSIBLE')
        self.assertEqual(refused['runtimeAssessment']['blockingInput'], blocking)
        self.assertEqual(refused['errorCode'], 'UNSUPPORTED_HISTORICAL_ACCOUNT')
        older = receipt_fields({'outcome': 'UNSUPPORTED', 'error': {'code': 'SOURCE_UNAVAILABLE'}})
        self.assertNotIn('runtimeAssessment', older)
        self.assertNotIn('uncataloguedActiveFeatureIds', older)


if __name__ == '__main__':
    unittest.main()
