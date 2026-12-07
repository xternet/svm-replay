"""Replay pinned prepared inputs using an existing Linux bundle, without builds."""

import argparse
import hashlib
import json
import os
import platform
import re
import sys
from pathlib import Path

from native_host import ARCHES, require_binary_arch
from native_matrix import encoded, verify_native_output
from probe import command
from release_archive import digest
from release_inputs import rebind_request


def qualify(bundle_path, bundle_pin, cases_path, cases_pin, output, timeout):
    if sys.platform != 'linux' or timeout <= 0:
        raise ValueError('prepared corpus needs a Linux host and positive per-case deadline')
    bundle_path, cases_path = (path.resolve(strict=True) for path in (bundle_path, cases_path))
    if digest(cases_path) != cases_pin:
        raise ValueError('case manifest pin differs')
    if digest(bundle_path) != bundle_pin:
        raise ValueError('bundle manifest pin differs')
    root = bundle_path.parent
    manifest = json.loads(bundle_path.read_bytes())
    if manifest['binary'] != 'bin/svm-replay' or manifest['catalog'] != 'catalog.json':
        raise ValueError('unexpected Linux bundle file paths')
    files = {row['path']: row for row in manifest['files']}
    cli, catalog_file = (root / manifest[key] for key in ('binary', 'catalog'))
    for path in (cli, catalog_file):
        if path.resolve() != path or digest(path) != files[str(path.relative_to(root))]['sha256']:
            raise ValueError(f'bundle file pin differs: {path.name}')
    arch = ARCHES[platform.machine()]
    require_binary_arch(cli, 'linux', arch)
    catalog = json.loads(catalog_file.read_bytes())
    if catalog['platform']['os'] != 'linux' or catalog['platform']['arch'] != arch:
        raise ValueError('bundle catalog is not for this Linux host')
    workers = {w['family']: w for w in catalog['workers']}
    rows = json.loads(cases_path.read_bytes())['cases']
    ids = set()
    if not rows:
        raise ValueError('no prepared cases selected')
    for row in rows:
        label = row['id']
        path = (cases_path.parent / row['file']).resolve(strict=True)
        if (not re.fullmatch(r'[A-Za-z0-9][A-Za-z0-9_-]*', label) or label in ids or row['family'] not in workers
                or not path.is_relative_to(cases_path.parent) or digest(path) != row['requestSha256']):
            raise ValueError(f'case identity, family or request pin differs: {label}')
        ids.add(label)

    output = output.resolve()
    output.mkdir()
    data = output / 'data'
    results = []
    report = {'scope': 'selected prepared cases on this Linux bundle only', 'status': 'FAIL',
              'selectedCases': len(rows), 'caseManifestSha256': cases_pin, 'bundleSha256': bundle_pin,
              'coordinatorSha256': files[manifest['binary']]['sha256'], 'cases': results}
    try:
        for row in rows:
            label = row['id']
            evidence = {'case': label, 'family': row['family'], 'status': 'FAIL'}
            results.append(evidence)
            path = (cases_path.parent / row['file']).resolve(strict=True)
            if not path.is_relative_to(cases_path.parent):
                raise ValueError(f'{label}: case request outside the input root')
            raw = path.read_bytes()
            if hashlib.sha256(raw).hexdigest() != row['requestSha256']:
                raise ValueError(f'{label}: request pin changed after preflight')
            original = json.loads(raw)
            original_binding = original['fixture']['runtime']['binding']['bindingHash']
            request = rebind_request(original, workers[row['family']])
            binding = request['fixture']['runtime']['binding']['bindingHash']
            prepared = output / (label + '.request.json')
            prepared.write_bytes(encoded(request))
            stdout = output / (label + '.stdout.json')
            status = command([str(cli), 'simulate', '--request', str(prepared), '--bundle', str(bundle_path),
                              '--bundle-sha256', bundle_pin, '--data-dir', str(data), '--cache', 'off'],
                             output, output / (label + '.stderr.log'), timeout, os.environ.copy(), stdout=stdout)
            evidence['process'] = status
            if status['status'] != 'PASS':
                raise RuntimeError(f'{label}: replay {status["status"]}')
            receipt = json.loads(stdout.read_bytes())
            if (receipt['outcome'] != 'COMPLETED' or receipt['currentStateFallback'] is not False
                    or receipt['verification']['status'] != 'PASS' or receipt['controlVerification']['status'] != 'PASS'):
                raise RuntimeError(f'{label}: exact verification did not pass')
            actual = (Path(receipt['receiptPath']).parent / receipt['output']['file']).resolve(strict=True)
            if not actual.is_relative_to(data):
                raise ValueError(f'{label}: output file outside run data directory')
            verify_native_output(actual.read_bytes(), receipt['output']['sha256'], binding, original_binding,
                                 row['outputSha256'])
            evidence.update(status='PASS', originalRequestSha256=row['requestSha256'],
                            nativeRequestSha256=digest(prepared), historicalOutputSha256=row['outputSha256'])
        report['status'] = 'PASS'
    finally:
        (output / 'summary.json').write_text(json.dumps(report, indent=2) + '\n')
    return report


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--bundle', type=Path, required=True)
    parser.add_argument('--bundle-sha256', required=True)
    parser.add_argument('--cases', type=Path, required=True)
    parser.add_argument('--cases-sha256', required=True)
    parser.add_argument('--output', type=Path, required=True)
    parser.add_argument('--timeout', type=int, required=True)
    args = parser.parse_args()
    print(json.dumps(qualify(args.bundle, args.bundle_sha256, args.cases, args.cases_sha256,
                            args.output, args.timeout)))
