# Gmail Notifier for KDE

Website for Gmail Notifier - lightweight system tray email notifier for KDE on Linux.

**[gmail-notifier.elevatech.xyz](https://gmail-notifier.elevatech.xyz)**

Built with [Astro](https://astro.build).

## Development

Uses pnpm 12 (set in `packageManager`). `pnpm-workspace.yaml` sets `minimumReleaseAge: 1440`:
pnpm installs only package versions that are at least 1 day old.

```sh
pnpm install
pnpm dev
```

## Build

```sh
pnpm build
```

## Update dependencies

```sh
pnpm update --latest
```
