# App Icons

The Sourcework icon is five lines of text whose short second and fourth lines
turn them into an S. It is drawn procedurally by
`scripts/dev/generate-app-icon.mjs`. Do not edit the PNG/ICNS/ICO files by hand.

To change the icon, edit the script, then regenerate:

```bash
node scripts/dev/generate-app-icon.mjs          # writes icons/icon.svg + public/favicon.svg
npx tauri icon crates/sourcework-desktop/icons/icon.svg -o crates/sourcework-desktop/icons
rm -rf crates/sourcework-desktop/icons/android crates/sourcework-desktop/icons/ios   # desktop-only app
sips -z 512 512 crates/sourcework-desktop/icons/icon.png --out crates/sourcework-desktop/icons/512x512.png
```
