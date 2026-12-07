"""Freeze and time real signature CLI attempts without modifying source fixtures."""

import argparse
import csv
import hashlib
import json
import os
import re
import shutil
from collections import Counter, defaultdict
from pathlib import Path

from probe import command

EPOCH_SLOTS = 432_000  # Mainnet's normal epoch schedule, applicable to this cohort.
MISMATCH_CODES = {'MISMATCH', 'TRACE_PARITY_MISMATCH', 'DEBUG_PARITY_MISMATCH'}


def selection(inputs: list[Path], epochs: tuple[int, int] | None) -> list[dict]:
    cases = {}
    qualifying_epochs = set()
    for index, path in enumerate(inputs):
        with path.open(newline='', encoding='utf-8') as stream:
            for row in csv.DictReader(stream):
                signature, slot = row['signature'], int(row['slot'])
                if not re.fullmatch(r'[1-9A-HJ-NP-Za-km-z]{1,88}', signature) or slot < 0:
                    raise ValueError(f'{path}: invalid signature or slot: {signature} at {slot}')
                epoch = slot // EPOCH_SLOTS
                if signature in cases and cases[signature]['slot'] != slot:
                    raise ValueError(f'{signature}: conflicting slots')
                cases[signature] = {'signature': signature, 'slot': slot, 'epoch': epoch}
                if index == 0 and epochs and row['chain_status'] == 'success':
                    qualifying_epochs.add(epoch)
    if epochs:
        first, last = epochs
        if not 0 <= first <= last:
            raise ValueError('invalid epoch range')
        missing = sorted(set(range(first, last + 1)) - qualifying_epochs)
        if missing:
            raise ValueError(f'missing epochs in successful preselection: {missing}')
    if not cases:
        raise ValueError('empty corpus')
    return sorted(cases.values(), key=lambda case: (case['slot'], case['signature']))


def classify(receipt: dict) -> str:
    outcome, error = receipt['outcome'], receipt.get('error')
    if outcome == 'MISMATCH' or (error and error['code'] in MISMATCH_CODES):
        return 'MISMATCH'
    if outcome != 'COMPLETED':
        return 'IMPOSSIBLE' if error else 'HARNESS_ERROR'
    if receipt.get('currentStateFallback') is not False:
        return 'HARNESS_ERROR'
    checks = [receipt.get('verification'), receipt.get('controlVerification')]
    if any(check and check.get('status') == 'MISMATCH' for check in checks):
        return 'MISMATCH'
    if all(check and check.get('status') == 'PASS' and check.get('metadataDivergences') == []
           for check in checks):
        return 'VERIFIED'
    return 'NOT_VERIFIABLE'


def receipt_fields(receipt: dict) -> dict:
    row = {'category': classify(receipt), 'outcome': receipt['outcome']}
    if receipt.get('error'):
        row['errorCode'] = receipt['error']['code']
    if receipt.get('runtimeAssessment') is not None:
        row['runtimeAssessment'] = receipt['runtimeAssessment']
    selected = receipt.get('runtimeSelection')
    if selected is not None:
        if 'uncataloguedActiveFeatureIds' in selected:
            row['uncataloguedActiveFeatureIds'] = selected['uncataloguedActiveFeatureIds']
        if 'missingInputs' in selected:
            row['runtimeSelectionMissingInputs'] = selected['missingInputs']
    return row


def sha256(path: Path) -> str:
    with path.open('rb') as stream:
        return hashlib.file_digest(stream, 'sha256').hexdigest()


def dump(path: Path, payload: dict) -> None:
    with path.open('x', encoding='utf-8') as stream:
        stream.write(json.dumps(payload, indent=2) + '\n')


def check_target(receipt: dict, case: dict, data: Path) -> None:
    stored = Path(receipt['receiptPath']).resolve(strict=True)
    if not stored.is_relative_to(data):
        raise ValueError('receipt path escapes run data directory')
    fixture = receipt['preparation']['fixture']
    path = (stored.parent / fixture['file']).resolve(strict=True)
    if not path.is_relative_to(stored.parent) or sha256(path) != fixture['sha256']:
        raise ValueError('prepared fixture path or hash differs from receipt')
    target = json.loads(path.read_bytes())['target']
    if (target['signature'], target['targetSlot']) != (case['signature'], case['slot']):
        raise ValueError('prepared target does not match frozen signature and slot')


def run(args: argparse.Namespace) -> int:
    if sha256(args.plan) != args.plan_sha256 or sha256(args.bundle) != args.bundle_sha256:
        raise ValueError('plan or bundle pin differs')
    plan = json.loads(args.plan.read_bytes())
    bundle = json.loads(args.bundle.read_bytes())
    cli = args.cli.resolve(strict=True)
    binary_pins = [row['sha256'] for row in bundle['files'] if row['path'] == bundle['binary']]
    binary_sha256 = sha256(cli)
    if binary_pins != [binary_sha256]:
        raise ValueError('CLI binary digest does not match bundle')
    catalog_pins = [row['sha256'] for row in bundle['files'] if row['path'] == bundle['catalog']]
    if len(catalog_pins) != 1:
        raise ValueError('bundle must name one pinned catalog')
    if plan['schema'] != 'svm-signature-corpus/v1' or not plan['cases']:
        raise ValueError('invalid or empty corpus plan')
    if not 1 <= args.timeout <= 3600 or args.max_requests < 1:
        raise ValueError('positive request and CLI deadline limits are required')
    registry = []
    if args.registry or args.registry_sha256:
        if not (args.registry and args.registry_sha256 and sha256(args.registry) == args.registry_sha256):
            raise ValueError('runtime registry or pin missing or different')
        registry = ['--runtime-registry', str(args.registry.resolve()),
                    '--runtime-registry-sha256', args.registry_sha256]
    output = args.output.resolve()
    output.mkdir(mode=0o700)
    data = output / 'data'
    data.mkdir()
    if args.seed_cache:
        shutil.copytree(args.seed_cache, data / 'cache')
    rows = []
    epochs: dict[int, Counter] = defaultdict(Counter)
    for index, case in enumerate(plan['cases']):
        stdout, stderr = (output / f'{index:04}.{suffix}' for suffix in ('stdout.json', 'stderr.log'))
        cmd = [str(cli), '--bundle', str(args.bundle.resolve()), '--bundle-sha256',
               args.bundle_sha256, '--tx', case['signature'], '--json', '--data-dir', str(data),
               '--timeout', str(args.timeout), '--max-requests', str(args.max_requests), *registry]
        row = dict(case, stdout=stdout.name, stderr=stderr.name)
        try:
            result = command(cmd, cli.parent, stderr, args.timeout + 35, os.environ, stdout=stdout)
            row.update(elapsedSeconds=result['elapsedSeconds'], exitCode=result['exitCode'])
            if result['status'] == 'TIMEOUT':
                row.update(category='IMPOSSIBLE', errorCode='HARNESS_TIMEOUT')
            else:
                receipt = json.loads(stdout.read_bytes())
                row.update(receipt_fields(receipt))
                if receipt['outcome'] == 'COMPLETED':
                    if receipt['catalogSha256'] != catalog_pins[0]:
                        raise ValueError('receipt catalog does not match bundle')
                    check_target(receipt, case, data)
                if row['category'] == 'VERIFIED' and result['exitCode'] != 0:
                    raise ValueError('verified receipt from a failed CLI process')
        except (OSError, ValueError, KeyError, TypeError) as error:
            row.update(category='HARNESS_ERROR', diagnostic=str(error))
        dump(output / f'{index:04}.case.json', row)
        print(json.dumps(row), flush=True)
        rows.append(row)
        epochs[case['epoch']][row['category']] += 1
    counts = Counter(row['category'] for row in rows)
    dump(output / 'summary.json', {'planSha256': args.plan_sha256, 'bundleSha256': args.bundle_sha256,
                                  'binarySha256': binary_sha256,
                                  'registrySha256': args.registry_sha256,
                                  'cases': len(rows), 'counts': counts, 'byEpoch': epochs,
                                  'timeoutSeconds': args.timeout, 'maxRequestsPerCase': args.max_requests,
                                  'seededCache': bool(args.seed_cache)})
    return int(bool(counts['HARNESS_ERROR']))


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    sub = parser.add_subparsers(dest='operation', required=True)
    plan = sub.add_parser('plan', help='freeze offline from the preselection followed by retained CSVs')
    plan.add_argument('inputs', type=Path, nargs='+')
    plan.add_argument('--epochs', type=int, nargs=2, metavar=('FIRST', 'LAST'))
    plan.add_argument('--output', type=Path, required=True)
    execute = sub.add_parser('run', help='run the real CLI using the configured provider and limits')
    for name in ('plan', 'bundle', 'cli', 'output'):
        execute.add_argument(f'--{name}', type=Path, required=True)
    for name in ('plan-sha256', 'bundle-sha256'):
        execute.add_argument(f'--{name}', required=True)
    execute.add_argument('--timeout', type=int, required=True)
    execute.add_argument('--max-requests', type=int, required=True)
    execute.add_argument('--seed-cache', type=Path)
    execute.add_argument('--registry', type=Path)
    execute.add_argument('--registry-sha256')
    args = parser.parse_args()
    if args.operation == 'run':
        return run(args)
    cases = selection(args.inputs, args.epochs)
    dump(args.output, {'schema': 'svm-signature-corpus/v1', 'epochs': args.epochs,
                       'inputSha256': [sha256(path) for path in args.inputs], 'cases': cases})
    print(f'{len(cases)} cases, plan SHA-256 {sha256(args.output)}')
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
