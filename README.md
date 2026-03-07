# COSMIC EPL Applet

COSMIC native applet untuk menampilkan:
- Premier League standings
- Premier League upcoming fixtures
- Logo kompetisi dan logo tim (dengan fallback)

## Build (Flatpak SDK)

```bash
flatpak run --command=sh org.freedesktop.Sdk//25.08 -c 'cd "$OLDPWD" && /usr/lib/sdk/rust-stable/bin/cargo check'
```

## Paket Flatpak lokal

```bash
flatpak-builder --user --install --force-clean build-dir com.qay.CosmicEplApplet.json
```

## Jalankan

```bash
flatpak run com.qay.CosmicEplApplet
```

Setelah install, applet akan muncul di daftar applet COSMIC.
