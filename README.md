<h1 align="center">
  <img src="build/appicon.svg" width="64" alt="">
  <br>
  mdoc
</h1>

<p align="center">
  <strong>Prepare sensitive documents for AI.</strong><br>
  Replace names and contact details with aliases on your device. Restore them in the reply.
</p>

<p align="center">
  <a href="https://lawkitt.com/mdoc/#demo"><strong>Try the demo</strong></a> ·
  <a href="https://lawkitt.com/mdoc/download/">Download</a> ·
  <a href="docs/privacy.md">Privacy</a> ·
  <a href="docs/development.md#build-from-source">Build</a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/names-dark.png">
    <img src="docs/images/names-light.png" width="100%" alt="A services agreement for a commercial lease review. The outline lists six sections, and the Names panel groups all six mentions of Alice Morgan under PERSON_1.">
  </picture>
  <br>
  <sub>mdoc 0.5.0 preview · <a href="https://github.com/lawkitt/mdoc/releases/tag/v0.4.0">Stable release 0.4.0</a></sub>
</p>

mdoc is a free, open-source app for Mac and Windows. It turns PDFs, scans and
Word files into editable Markdown on your computer.

You choose what to replace, from participant names in interview transcripts
to phone numbers in support tickets and bank details on invoices. Documents
in the same Project share aliases, so you can follow the same person across
multiple files.

## Try it without an AI account

The [fictional services agreement](docs/product-media/Services%20Agreement.md)
mentions **Alice Morgan** six times. In this example, all six become `PERSON_1`
and **Northbridge Legal Ltd** becomes `ORG_1`.

1. Copy the agreement from GitHub, paste it into mdoc and scan for names.
   Review the suggestions, mark anything missing and apply the replacements.
2. Choose **Share → Copy for AI**. Paste the text into a local editor to check
   what an AI tool would see.
3. Paste this sample into **AI reply** in mdoc. If your aliases differ, use
   the ones from your copy.

```text
PERSON_1 represents ORG_1.
```

You should see **Alice Morgan represents Northbridge Legal Ltd.**

> [!WARNING]
> **Review the entire copy before sharing it with an AI tool.** Detection can
> miss names. Dates, amounts and context can still identify someone.

## What stays on your computer?

mdoc keeps your files, notes and the names behind each alias in an encrypted
Vault. Once you download the models, you can recognize text in scans (OCR),
replace names and restore replies offline.

When you paste text into an AI tool, its data policy applies. The optional
[AI connector](docs/privacy.md#ai-connector-preview) lets Claude Desktop or
ChatGPT read reviewed text from one Project you share. It’s off by default.

## Install

Get the [latest release](https://github.com/lawkitt/mdoc/releases/latest)
or follow the [installation guide](https://lawkitt.com/mdoc/download/).

- **macOS 12+** (Apple silicon) — `_arm64.dmg`, signed and notarized.
- **Windows** (x64) — `_x64-setup.exe`, unsigned.

---

[Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Development](docs/development.md) · [Product media](docs/product-media/README.md)

[GPL-3.0-or-later](LICENSE) with [additional permission for app stores](LICENSE-APP-STORES.md) · [Third-party licenses](THIRD-PARTY-LICENSES.html)
