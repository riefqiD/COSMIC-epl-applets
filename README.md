# COSMIC EPL Applet

Native **COSMIC** panel applet for football-data.org leagues with standings, fixtures, results, and logo support.

## Features

- Multi-league support (`type=LEAGUE` from football-data.org)
- Tabs: `Standings`, `Fixtures`, `Results`, `Settings`
- Competition and team logos (with fallback placeholders)
- Fixture-first panel UX:
  - fixed primary text for the nearest fixture
  - marquee text cycling through next fixtures (up to 5, then loops)
- Panel width target: `840px`
- Popup width: `820px` (`580px` height)
- Team filter as icon-only grid
- API key input with native paste UX:
  - `Ctrl+V` / `Ctrl+Shift+V`
  - right-click context menu `Paste`
  - hide/show key toggle (masked by default)
- Time zone override:
  - `System (Local)` or `UTC-12:00` to `UTC+14:00` (30-minute step)

## Tech Stack

- **Language:** Rust (Edition 2024)
- **UI/Applet:** `libcosmic` + `iced` (COSMIC native applet API)
- **Async runtime:** `tokio`
- **HTTP client:** `reqwest` (rustls)
- **Serialization:** `serde`, `serde_json`
- **Date/Time:** `chrono`
- **Image/logo pipeline:** `image`, `usvg`, `resvg`, `tiny-skia`
- **Error handling:** `thiserror`, `anyhow`
- **Packaging:** Flatpak (`org.freedesktop.Platform/Sdk 25.08`)

## Data Source

- API: `https://api.football-data.org/v4`
- Authentication: `X-Auth-Token` header
- You need your own API key from football-data.org.

## Requirements

- POP!_OS / COSMIC session
- Flatpak installed
- Runtimes/extensions:
  - `org.freedesktop.Platform//25.08`
  - `org.freedesktop.Sdk//25.08`
  - `org.freedesktop.Sdk.Extension.rust-stable//25.08`

Install runtime dependencies:

```bash
flatpak install -y flathub \
  org.freedesktop.Platform//25.08 \
  org.freedesktop.Sdk//25.08 \
  org.freedesktop.Sdk.Extension.rust-stable//25.08
```

## Build and Install (Local Flatpak)

### Option A: If `flatpak-builder` exists on host

```bash
flatpak-builder --user --install --force-clean build-dir com.qay.CosmicEplApplet.json
```

### Option B: Using Flatpak Builder app (`org.flatpak.Builder`)

```bash
flatpak run --filesystem="$PWD" --filesystem="$HOME/.cargo" \
  --command=flatpak-builder org.flatpak.Builder \
  --user --install --force-clean "$PWD/build-dir" "$PWD/com.qay.CosmicEplApplet.json"
```

## Run

```bash
flatpak run com.qay.CosmicEplApplet
```

Then add **EPL Applet** from COSMIC panel applet list.

## Development (Check/Test)

Use SDK toolchain from Flatpak:

```bash
flatpak run --devel \
  --filesystem="$PWD" \
  --filesystem="$HOME/.cargo" \
  --share=network \
  --command=sh org.freedesktop.Sdk//25.08 -c '
    export PATH=/usr/lib/sdk/rust-stable/bin:$PATH
    export CARGO_HOME="$HOME/.cargo"
    cd "$PWD"
    cargo check --offline
    cargo test --offline
  '
```

## Configuration

Config path:

```text
~/.config/cosmic/com.qay.CosmicEplApplet/v3/
```

Important fields:

- `api_key`
- `selected_competition_code`
- `selected_team_by_competition`
- `selected_team_id`
- `default_tab`
- `refresh_interval_minutes`
- `timezone_offset_minutes`

## Project Structure

```text
src/
  app.rs        # UI, state, message flow, panel/popup
  api.rs        # football-data API client + cache/error mapping
  config.rs     # config schema + migration
  logo.rs       # logo fetch/decode/cache pipeline
  model.rs      # domain models + payload parsing
res/            # desktop file + icons
com.qay.CosmicEplApplet.json  # Flatpak manifest
```

## Troubleshooting

- Applet UI does not update after reinstall:
  - remove applet from panel and add again
  - if needed, logout/login once
- Verify installed build:

```bash
flatpak info com.qay.CosmicEplApplet
```

- API errors:
  - verify API key in popup settings
  - check internet/network access
  - handle rate limit (`429`) by waiting before refresh

## License

`GPL-3.0-only` (see `Cargo.toml`).
