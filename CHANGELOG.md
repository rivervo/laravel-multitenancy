# Changelog

All notable changes to this package are documented here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/).

## Unreleased

## 0.6.0 — 2026-12-30

- Requires laravel-rust 0.7, laravel-rust-console 0.7 and laravel-rust-core 0.7 (no code changes). Applications on laravel-rust 0.5 stay on the previous release. This release covers both laravel-rust 0.6 and 0.7.
- Cargo.lock updated to the latest compatible dependencies.

## 0.5.0 — 2026-12-24

- Requires laravel-rust 0.5 (no code changes). Applications on laravel-rust 0.4 stay on the previous release.

## 0.4.0 — 2026-12-17

- Requires laravel-rust 0.4 (no code changes). Applications on laravel-rust 0.3 stay on the previous release. Thanks @MElkmeshi, #2.
- Cargo.lock updated to the latest compatible dependencies, including tokio 1.54.2 (#1).

## 0.3.0 — 2026-12-09

- Requires laravel-rust 0.3 (unified database API without sqlx; migrations take `laravel::db::Transaction` instead of `AnyTransaction`). Applications on laravel-rust 0.2 stay on the previous release.
- Requires laravel-rust-console and laravel-rust-core 0.3, the internal crates of laravel-rust 0.3 this package uses directly.

## 0.2.0 — 2026-12-04

- Requires laravel-rust 0.2. Its `laravel::db::migrations!` macro is now declared at module level (`laravel::db::migrations!(fn migrations = "...");`), so applications on laravel-rust 0.1 stay on the previous release.

## 0.1.0 — 2026-12-02

First release, following spatie/laravel-multitenancy 4.3.2.
