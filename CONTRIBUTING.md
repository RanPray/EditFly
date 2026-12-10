# Contributing to EditFly

Thanks for helping. Bug reports, translations and code are all welcome.

## Reporting a bug

Open an issue with:

- your phone model and Android version
- what you did, what you expected, and what happened
- a screen recording if the bug is visual

## Code

1. Read [docs/building.md](docs/building.md) and run the app on the desktop first.
2. Keep changes small and focused. One fix or feature per pull request.
3. Run `cargo check` for the desktop and for `aarch64-linux-android` before you open the pull request.
4. Porting a feature from `legacy/web`? Mention the prototype file it comes from.

## Translations

UI strings live in `rust/src/i18n.rs`. The source strings are Indonesian. Add a language by adding a table and a match on its locale code.

## License

By contributing, you agree that your contribution is licensed under the GPL-3.0.
