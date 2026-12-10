# Keep successful checks quiet without losing typed failure diagnostics.
check_bundle() {
    diagnostic=$1
    shift
    if "$@" > "$work/doctor.json"; then
        return 0
    fi
    cat "$work/doctor.json" >&2
    fail "$diagnostic"
}

# Native code owns bundle validation and installation, including every worker pin.
install_bundle() {
    bundle=$work/payload/bundle
    binary=$bundle/bin/svm-replay
    [ -f "$binary" ] && [ -x "$binary" ] || fail 'missing executable native CLI binary'
    [ -f "$bundle/bundle.json" ] || fail 'missing bundle manifest'
    version=$("$binary" --version) && [ "$version" = 'svm-replay 0.3.1' ] || fail 'native CLI version mismatch: expected svm-replay 0.3.1'
    bundle_pin=$(sha256 "$bundle/bundle.json")
    check_bundle 'bundle verification failed' "$binary" doctor --json \
        --bundle "$bundle/bundle.json" --bundle-sha256 "$bundle_pin"
    mkdir -p -- "$(dirname -- "$prefix")"
    "$binary" bundle install --bundle "$bundle/bundle.json" --bundle-sha256 "$bundle_pin" --output "$prefix" || fail "native installation failed; inspect partial directory: $prefix"
    for item in runtime-sources coordinator-license-additions LICENSE NOTICE; do
        if [ -e "$work/payload/$item" ]; then
            cp -R -- "$work/payload/$item" "$prefix/$item" || fail "cannot preserve $item; installation not activated"
        fi
    done
    check_bundle 'installed bundle verification failed; installation not activated' \
        "$prefix/bin/svm-replay" doctor --json
    mkdir -p -- "$bin_dir"
    quoted=$(printf '%s' "$prefix/bin/svm-replay" | sed "s/'/'\\\\''/g")
    (set -C; printf '#!/bin/sh\nexec '\''%s'\'' "$@"\n' "$quoted" > "$bin_dir/svm-replay") || fail 'launcher already exists or cannot be created'
    chmod 755 "$bin_dir/svm-replay" || fail 'cannot make launcher executable'
    printf '\nInstalled SVM Replay 0.3.1: %s\n' "$prefix"
    printf 'Add this directory to PATH if needed: %s\nVerify: svm-replay --version\nThen run: svm-replay demo\n' "$bin_dir"
}
