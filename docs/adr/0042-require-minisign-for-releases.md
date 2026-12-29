# 0042: A release needs a verified Minisign signature

Status: accepted. Amends [ADR 0003](0003-packaging-and-releases.md) and [ADR 0034](0034-releases-build-on-github.md).

The publish job requires the GitHub Actions secret `RELEASE_SIGNING_KEY` and the public key stored as minisign.pub in the release packaging directory. It signs `SHA256SUMS`, verifies the result with the committed public key and uploads the signature and public key beside the manifest. A missing key or failed verification stops publication.

The owner generates the key locally with `minisign -G -W -p minisign.pub -s minisign.key` in a private directory, keeps a protected backup and stores the secret with `gh secret set RELEASE_SIGNING_KEY < minisign.key`. Only the public key is committed.

The owner-approved `sign-release.yml` workflow can add the signature and public key to alpha 10. It signs the downloaded manifest byte for byte and never replaces a published file. On retry, it checks any existing signature and key before uploading missing assets.
