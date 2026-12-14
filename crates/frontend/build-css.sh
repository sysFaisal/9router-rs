#!/bin/sh
# Kompilasi globals.css (Tailwind v4) menjadi CSS polos untuk Trunk.
# Dijalankan dari root repo; input relatif ke root agar klausa
# source("../../") dan @import material-symbols di globals.css ter-resolve.
set -eu
cd "$(dirname "$0")/../.."
npx -y @tailwindcss/cli -i src/assets/globals.css -o crates/frontend/assets.css
