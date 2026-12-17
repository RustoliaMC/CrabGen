# Changelog

## Unreleased

- Read and validate Anvil allocation tables, timestamps, chunk headers and sidecars.
- Decode and encode gzip, zlib, uncompressed and lz4-java block streams.
- Create fresh region files with explicit finalization and verified copy example.
- Add single-region edit, delete and compact operations with bounded stream
  validation, a writer lock, staged verification and recoverable publication.
- Preserve retained external streams and expose timestamps of vacant slots.
- Add an independent package consumer and Java codec readback checks.
