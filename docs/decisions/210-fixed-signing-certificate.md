# 2026-12-27 TestFlight signs with one fixed certificate from a secret

The user decided that the upload to TestFlight signs with one fixed Apple certificate, kept with its private
key in secrets of the environment `release`, and never creates one. Archiving without a certificate is not
an alternative. The user creates and revokes certificates and enters the secrets. The macOS app keeps its
own secrets.

Why: every run is a new computer without a key, so Xcode created a certificate through the API each time
until the account was full, and the uploads of 0.7.1 to 0.7.3 failed.

Replaces the automatic signing in which Xcode created an "Apple Development" certificate per run.
