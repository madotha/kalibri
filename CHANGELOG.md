# Changelog

All notable changes to Kalibri are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses
[Semantic Versioning](https://semver.org/).

The version in `backend/Cargo.toml`, `frontend/package.json` and the top section of this file must agree
(`scripts/repo-check.sh` checks it). While a release is in preparation the version ends in `-dev` and the top
section is `[Unreleased]`; a release replaces `-dev` and renames that section to `[X.Y.Z] - date`.

## [Unreleased]

### Added

- Concept, licence and repository checks.
- Development tooling: the `./dev` script with pinned PostgreSQL, Rust and Node.js containers (only Docker is
  needed), an explicit network range per checkout, resource limits and a build lock.
- Backend skeleton: configuration that lists every problem at once, JSON or text logging, problem+json errors,
  `GET /api/v1/health`, the `healthcheck` subcommand and `./dev serve`.
- Database base: `DATABASE_URL`, migrations that run at start, the first tables (instance settings, users,
  sessions, audit log), a health check that answers `503` without a database, and `./dev prepare`.
- Frontend skeleton: SvelteKit static app with a start page, light and dark design tokens, the first base
  components, German and English texts, and Swiss number, money and date formats.
