# Sourcework Website

Static site and documentation portal built with zero external dependencies from `docs/user/`, `docs/screenshots/`, and `public/favicon.svg`.

## Build locally

```bash
node docs/site/build.mjs --base-path=/
```

Output is written to `docs/site/_site/` (gitignored). Preview locally with:

```bash
python3 -m http.server 8787 --directory docs/site/_site
```

## Optional hero demo video

Drop a short screen recording at `docs/screenshots/demo.mp4` and rebuild — the builder automatically adds a **Demo** tab as the first hero item.

## Deployment

`.github/workflows/pages.yml` rebuilds and deploys to GitHub Pages whenever `docs/site/`, `docs/user/`, or `docs/screenshots/` change on `main`, or when a new `app/v*` release is published (so download links update automatically).
