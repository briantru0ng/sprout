# storage-database-encryption

## Purpose
makes the database file, and any copy of it, unreadable without `SPROUT_KEY`.

## Where it lives
- `src/sqlite.rs`: `Db::open` sets the key and checks that encryption is really on
- `src/crypto.rs`: `derive` makes a separate key for each purpose

## Behavior
- a wrong key, or a file that isn't encrypted, stops the start and changes nothing
- bank tokens and authenticator secrets are encrypted again inside, with another key
- each separate space has its own file and key, both worked out from `SPROUT_KEY` and the login

## Constraints & decisions
- sqlcipher replaces sqlite with the same functions, so there's still no crate
- the labels given to `derive` can't change, or existing data can't be opened
- the app was once called stash: `src/config.rs` still accepts `STASH_KEY` and `stash-*.db`, so an
  older install keeps its history
- the key is in `.env` on the same machine: this protects copies, not a taken-over server
- temporary data stays in memory, or it would be written unencrypted

_Updated: 2026-12-26_
