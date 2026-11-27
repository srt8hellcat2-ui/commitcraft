# ArtCraft Launcher submission

Apply `catalog-entry.patch` to [storytold/craft-launcher-assets](https://github.com/storytold/craft-launcher-assets). It appends the row to `catalog.toml` and installs the 128 × 128 PNG at its hash-addressed icon path with attribution and license. ArtCraft Services can configure the release channel after the first packaged release is published. The launcher generates `AppKind::Community` from `kind = "community"`. Maintainers can review the installer identities, approve the community source, and publish the signed catalog through their existing process. Set `mac_team` after verifying a release signed by the CommitCraft Apple Developer team.

The 128 × 128 icon was drawn for this submission using the CommitCraft palette and a simple Git branch motif.
