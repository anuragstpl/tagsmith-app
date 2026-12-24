# Tagsmith

An NFC tag reader and writer for Android and iOS. Hold a tag to the phone to see what's on
it (links, Wi-Fi networks, contacts, text, phone numbers, emails, places, apps) along with
the chip type, ID and memory, and act on it in one tap. Write your own tags (one at a time
or many in a row), copy a tag to a blank one, erase it, or lock it for good. Saved records
and a scan history keep everything at hand. Free, with one banner ad.

Built with [Tauri 2](https://tauri.app): a Rust core shared by Android and iOS (NDEF
encoding and decoding, the history), native NFC in Kotlin (reader mode) and Swift (Core
NFC), and an HTML/TypeScript interface.

## What it fixes

The 1- and 2-star reviews of popular paid NFC tools keep coming back to the same things, so:

- **"Writing Wi-Fi tags is paid"**: every record type is free, including Wi-Fi and contacts.
- **"Can't tell why a write failed"**: the app says what went wrong (locked tag, too much
  data for the chip, tag moved away) and shows how much of the tag a record will use before
  you write.
- **"Locked my tag by accident"**: locking is off by default and asks for confirmation.
- **"Other apps pop up while scanning"**: while Tagsmith is open, tags come to Tagsmith.

## Layout

| Path | What |
| --- | --- |
| `crates/tagsmith-core` | NDEF records and messages, Wi-Fi credentials, vCards, URIs, history (with tests) |
| `src-tauri` | App commands: encode, decode, history, saved records |
| `plugins/mobilekit` | Native bits: NFC reader mode and writing, Wi-Fi join, AdMob banner, rating prompt (Kotlin + Swift) |
| `src` | Screens: read, write, saved, history |
| `branding` | Icon and store graphics |

## Build

```
npm ci
npm run tauri android build -- --aab
```

Tests: `cargo test --manifest-path crates/tagsmith-core/Cargo.toml`.

Privacy policy: [PRIVACY.md](PRIVACY.md).
