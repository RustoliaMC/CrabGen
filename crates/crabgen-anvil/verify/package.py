"""Package locally, build an isolated consumer, check the edited copy."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess


def snapshot(folder):
    return {p.name: hashlib.sha256(p.read_bytes()).digest()
            for p in folder.iterdir() if p.is_file()}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--out', type=Path, required=True, help='New test directory')
    parser.add_argument('--lz4-java', type=Path, help='Optional lz4-java jar for independent readback')
    args = parser.parse_args()
    root = args.out.resolve()
    root.mkdir(parents=True, exist_ok=False)
    crate = Path(__file__).resolve().parent.parent
    target = root / 'build'
    env = {**os.environ, 'CARGO_BUILD_JOBS': '2', 'CARGO_TARGET_DIR': str(target)}
    subprocess.run(['cargo', 'package', '--offline', '--allow-dirty', '-p', 'crabgen-anvil'],
                   cwd=crate, env=env, check=True)
    # Use the archive Cargo itself unpacked for package verification.
    [package] = [path for path in (target / 'package').glob('crabgen-anvil-*') if path.is_dir()]
    manifest = (package / 'Cargo.toml').read_text(encoding='utf8')
    if 'license = "GPL-3.0-only"' not in manifest or 'workspace = true' in manifest:
        raise RuntimeError('Missing standalone license or unresolved workspace field')
    if (package / 'LICENSE').read_bytes() != (crate / 'LICENSE').read_bytes():
        raise RuntimeError('License missing or altered in package')
    consumer = root / 'independent'
    binaries = consumer / 'src/bin'
    binaries.mkdir(parents=True)
    cargo = ('[package]\nname="verify-anvil"\nversion="0.0.0"\nedition="2024"\n'
             '[workspace]\n[dependencies]\n'
             f'crabgen-anvil={{path={json.dumps(package.as_posix(), ensure_ascii=False)}}}\n')
    (consumer / 'Cargo.toml').write_text(cargo, encoding='utf8')
    shutil.copyfile(crate / 'verify/consumer.rs', binaries / 'consumer.rs')
    shutil.copyfile(package / 'examples/edit_copy.rs', binaries / 'edit_copy.rs')

    def run(name, *argv):
        subprocess.run(['cargo', 'run', '--offline', '--bin', name, '--', *argv],
                       cwd=consumer, check=True, env=env)

    original, copy = root / 'original', root / 'copy'
    run('consumer', original)
    before = snapshot(original)
    run('edit_copy', original / 'r.-1.1.mca', copy, '-24', '32')
    if before != snapshot(original):
        raise RuntimeError('Source files changed while editing a copy')
    print(f'Standalone package verified, {len(before)} original files unchanged', flush=True)
    if args.lz4_java:
        java = Path(os.environ['JAVA_HOME']) / 'bin/java' if 'JAVA_HOME' in os.environ else 'java'
        subprocess.run([java, '-XX:ActiveProcessorCount=2', '-Xmx256m',
                        '-cp', args.lz4_java.resolve(), crate / 'verify/CodecCheck.java',
                        original, copy], cwd=root, check=True)


if __name__ == '__main__':
    main()
