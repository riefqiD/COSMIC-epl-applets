set shell := ["bash", "-cu"]

app_id := "com.qay.CosmicEplApplet"
manifest := "com.qay.CosmicEplApplet.json"
build_dir := "build-dir"

check:
    flatpak run --command=sh org.freedesktop.Sdk//25.08 -c 'cd "$OLDPWD" && /usr/lib/sdk/rust-stable/bin/cargo check'

test:
    flatpak run --command=sh org.freedesktop.Sdk//25.08 -c 'cd "$OLDPWD" && /usr/lib/sdk/rust-stable/bin/cargo test'

build-flatpak:
    flatpak-builder --user --install --force-clean {{build_dir}} {{manifest}}

run-flatpak:
    flatpak run {{app_id}}
