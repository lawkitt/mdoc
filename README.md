<h1 align="center">
  <img src="build/appicon.svg" width="88" alt="">
  <br>
  mdoc
</h1>

<p align="center">
  <strong>Replace client names before you ask AI. Restore them in the reply.</strong>
</p>

<p align="center">
  <a href="https://github.com/lawkitt/mdoc/releases/latest"><strong>Download for macOS and Windows</strong></a> ·
  <a href="https://lawkitt.com/mdoc/#demo-title">Demo</a> ·
  <a href="docs/privacy.md">Privacy</a> ·
  <a href="docs/development.md#build-from-source">Build from source</a>
</p>

<p align="center">
  <picture>
    <source media="(max-width: 600px)" srcset="docs/images/round-trip-mobile.svg">
    <img src="docs/images/round-trip.svg" width="100%" alt="In a fictional agreement, Northbridge Legal Ltd appoints Alice Morgan as counsel. The AI copy reads “ORG_1 appoints PERSON_1 as counsel.” Back in mdoc, the summary reads “Alice Morgan represents Northbridge Legal Ltd.”">
  </picture>
</p>

mdoc turns Word files, PDFs and scans into editable Markdown on your computer.
You choose which names, addresses, phone numbers and bank details to replace.
Documents in the same Project share a set of aliases.

## Try it with a contract

1. Open the [fictional services agreement](docs/product-media/Services%20Agreement.md)
   in mdoc and scan it for names.
2. Check each proposed alias, mark anything mdoc missed and replace the
   selected details.
3. In **Share**, choose **Copy for AI**. Paste the text into your AI tool and ask
   “Who represents whom, and what is due by 30 September?”
4. Paste the answer into mdoc’s **AI reply** box to restore the names.

> [!WARNING]
> **Check the entire AI copy before sharing.** Pseudonymization can miss names.
> Dates, amounts and context can still identify someone.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/names-dark.png">
    <img src="docs/images/names-light.png" width="100%" alt="A services agreement for a commercial lease review. The outline lists six sections, and the Names panel groups all six mentions of Alice Morgan under PERSON_1.">
  </picture>
  <br>
  <sub>mdoc 0.5.0 preview · All six mentions of Alice Morgan share the alias <code>PERSON_1</code>.</sub>
</p>

## What stays on your computer?

mdoc keeps your files, notes and the names behind each alias in an encrypted
Vault. Once you download the models, you can recognize text in scans (OCR),
replace names and restore replies offline.

When you paste text into an AI tool, its data policy applies. The optional
[AI connector](docs/privacy.md#ai-connector-preview) lets Claude Desktop or
ChatGPT read reviewed text from one Project you share. It’s off by default.

## Install

Download the installer for your computer from the [latest release](https://github.com/lawkitt/mdoc/releases/latest).

| Platform | File ending | Signing |
| --- | --- | --- |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/apple-dark.svg"><img src="docs/images/apple-light.svg" width="16" alt=""></picture> macOS 12+ · Apple silicon | `_arm64.dmg` | Signed and notarized |
| <picture><source media="(prefers-color-scheme: dark)" srcset="docs/images/windows-dark.svg"><img src="docs/images/windows-light.svg" width="16" alt=""></picture> Windows · x64 | `_x64-setup.exe` | Unsigned |

---

[Changelog](CHANGELOG.md) · [Roadmap](ROADMAP.md) · [Development](docs/development.md) · [Product media](docs/product-media/README.md)

[GPL-3.0-or-later](LICENSE) with [additional permission for app stores](LICENSE-APP-STORES.md) · [Third-party licenses](THIRD-PARTY-LICENSES.html)
