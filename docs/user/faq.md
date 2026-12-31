# Frequently Asked Questions

Short answers about Sourcework. For step-by-step fixes, see [Troubleshooting](troubleshooting.md).

## Table of Contents

- [General](#general)
- [Privacy and security](#privacy-and-security)
- [Features](#features)
- [Moving from Lattice](#moving-from-lattice)
- [Backups, export and sync](#backups-export-and-sync)
- [Limits and performance](#limits-and-performance)
- [Technical](#technical)
- [Getting help](#getting-help)

---

## General

### What is Sourcework?

Sourcework is a local-first desktop knowledge base. You import files and web pages. Sourcework indexes them on your computer, so you can search them by keyword and by meaning and ask questions in Chat. Every answer cites the passages it came from.

Around that core are:

- a Journal for notes and daily pages
- References for sources you collect
- Explorer, for chatting about a folder on disk such as a code project
- Studio, for learning programs and flashcards
- Review, for reviewing Git diffs, GitHub PRs, GitLab MRs, documents and folders side by side with domain Lenses and inline Edit mode

### What file types can I import?

- **Documents:** `.txt`, `.md`, `.markdown`, `.pdf`, `.docx`, `.rtf`, `.odt`, `.xlsx`, `.pptx`
- **Web pages:** `.html`, `.htm`, or a URL (one at a time, or a list) from the Import page
- **Data and config:** `.csv`, `.tsv`, `.json`, `.xml`, `.yaml`, `.yml`, `.toml`, `.ini`, `.conf`, `.config`, `.sql`, `.graphql`, `.gql`
- **Code:**
  - Rust, JavaScript and TypeScript (including `.jsx` and `.tsx`)
  - CSS, Sass and Less
  - Python, C and C++, Go
  - Java, Kotlin, Scala, Clojure
  - Ruby, PHP, Swift, R, Objective-C, Elixir, Erlang
  - shell scripts (`.sh`, `.bash`, `.zsh`, `.fish`, `.ps1`, `.bat`, `.cmd`)
- **Audio:** `.mp3`, `.wav`, `.ogg`, `.flac`, `.aac`, `.m4a`. Audio is transcribed on your computer, and the transcript becomes a searchable document. This needs a transcription model from the model catalog.

Not supported: images, WMA audio, older Office formats (`.doc`, `.xls`, `.ppt`) and e-books. Scanned PDF pages need the OCR model; see [Does it support OCR?](#does-it-support-ocr)

### Is it free?

Yes. Sourcework is released under the MIT License (see the `LICENSE` file). You can use it, change it and redistribute it under that license.

### Does it work offline?

Yes, once your models are downloaded. Importing, indexing, search, local chat, notes and backups all run on your computer. See [What leaves my computer?](#what-leaves-my-computer) for the things that do use the network.

### Which systems does it run on?

Windows 10/11 (x64), macOS 13.3 or later on Apple Silicon, and Ubuntu 24.04 LTS (x64). An Intel Mac build is being qualified and runs models on the CPU. See [platform support](../development/platform-support.md).

### How much disk space and memory does it need?

Most of the space goes to models. On first run, Sourcework suggests a chat model and an embedding model that fit your machine's memory and graphics hardware. It shows the total download size and checks that you have the space before downloading. Expect several GB. Your library adds a copy of each imported file plus its search index.

---

## Privacy and security

### Is my data private?

Your documents, notes, conversations and indexes are stored on your computer. There's no account and no telemetry. Local models run on your computer.

### What leaves my computer?

Only these things, and only when you use them:

- **Model downloads** from Hugging Face. If you save a Hugging Face token, it's sent to Hugging Face with your downloads.
- **URL imports.** Sourcework fetches the page you asked for.
- **Web search and Wikipedia** in Chat. These run only when you turn them on for a turn (`/web`, `/wiki`, or their chips). Web search sends its queries to the finders switched on in **Settings → Search & Indexing → Web Sources**, then reads the pages they find. Finders include web search engines such as DuckDuckGo, scholarly indexes, package registries, code hosts and other public sources. The ones that need no key are on by default. Brave, Tavily and Exa stay off until you add a key, SearXNG until you set your own instance, and Crossref and Unpaywall until you enter a contact email, which is sent to them. Wikipedia queries go to wikipedia.org.
- **Studio research.** Preparing and checking Studio outlines and lessons can search the web the same way to find references, and reads the pages it picks.
- **Internet Archive.** When a page won't load, Sourcework asks archive.org for a saved copy, which sends it the page's address. This is on by default. Turn off **Read pages from the Internet Archive** in **Settings → Search & Indexing → Web Sources** to stop it.
- **Cloud models.** If you choose OpenAI, Anthropic, or Google as a chat source, your prompts and the passages retrieved from your library are sent to that provider.
- **Your own servers.** A llama.cpp, Ollama, or OpenAI-compatible server you point Sourcework at, and any custom tools you add in **Settings → Models & AI → Tools**.
- **Code hosts.** Only if you add a GitHub or GitLab host and a token in **Review**. Sourcework then asks that host for the pull or merge requests you open, and sends what you choose to publish: comments, replies and reviews. The token stays in your keychain. Avatars are fetched by Sourcework, and pictures in a description only when you press **Load images**. With a cloud model, a review chat sends that turn's prompt and what the chat reads to the provider, like any chat.
- **Update checks**, only when you click **Check for updates**.

**Settings → System → Privacy** has switches for anonymous usage statistics and crash reports. Both are off by default, and this version doesn't send either. Crash reports are only written to the `crashes/` folder in Sourcework's app data. OpenTelemetry trace export is a developer-only build option and is not included in release builds.

### Where is my data stored?

In Sourcework's app data folder: `~/Library/Application Support/tech.sourcework.desktop/` on macOS, `%APPDATA%\tech.sourcework.desktop\` on Windows, and `~/.local/share/tech.sourcework.desktop/` on Linux. A few things live elsewhere:

- Downloaded models are in `~/.cache/sourcework/models/`.
- Sourcework's copies of imported files are in `~/.sourcework/files/`.
- Log files are in a separate `sourcework/logs` folder.

The full table is in [Troubleshooting](troubleshooting.md#where-sourcework-keeps-things).

### What happened to my Lattice files?

Sourcework used to be called Lattice. The first time it starts, it renames what Lattice kept, once:

- `~/.lattice` becomes `~/.sourcework`, and the downloaded models move with their folder to `~/.cache/sourcework`.
- Your notes folder `~/Lattice` becomes `~/Sourcework`. If you chose a notes folder yourself, or already have a folder called `Sourcework`, your notes stay where they are. If another app, such as Obsidian, opens `~/Lattice`, point it at the new folder.
- The app data folder `tech.lattice.app` becomes `tech.sourcework.desktop`.
- Keys and tokens saved in your system keychain get a new name when Sourcework first needs each one. Your system may ask whether Sourcework may read it, and macOS may ask about the microphone again.
- The database `lattice.db` becomes `sourcework.db`. A copy from before the change is kept in `backups/before-sourcework-names.db` in the app data folder; delete it when you no longer want it.

Nothing is deleted, and if the change is interrupted, the next start finishes it. Quit Lattice first if it is still running. Backups and course files made with Lattice still open.

### Is the database encrypted?

The local database isn't encrypted. It's protected by your user account's file permissions. To protect it at rest, turn on full-disk encryption (FileVault, BitLocker or LUKS).

Off-device backup archives *are* encrypted, and API keys for cloud providers are kept in your system keychain, not in a file.

### Is it safe to import sensitive documents?

Imported documents are processed on your computer and stay there, unless you choose a cloud chat provider or turn on web search. Even then, only a turn's question and the passages chosen for it are sent, not your library. Use full-disk encryption, and keep your backups somewhere you trust.

---

## Features

### How does search work?

The Search page (⌘1) has three modes:

- **Keyword** matches the words you type.
- **Semantic** matches meaning, using an embedding model on your computer.
- **Hybrid**, the default, blends the two.

Hybrid finds a document about "the offsite" even when you search for "team retreat", and still ranks exact matches well.

### Can Chat search the web?

Yes, when you ask it to:

- `/web` lets an answer search the web.
- `/wiki` searches Wikipedia.
- `/deep` turns on deep research, which runs several rounds of searching and reading. It's slower.
- `/docs` makes every answer search your documents.

### Does a chat remember what I told it earlier?

Partly, and it's worth knowing exactly how much.

A long conversation eventually won't fit in the model's context window, so older messages stop being sent. To keep requirements from getting lost that way, Sourcework reads the older part of the conversation and records the constraints, decisions, goals and preferences it finds. It stores each one with the exact quotation from your message that it came from, and adds the required items to every later prompt in that conversation. This is on by default. The switch is **Remember requirements in a conversation** in **Settings → Models & AI → Tuning**.

This doesn't remember everything you said. Finding those items is itself a model step, and it can miss things or misread them. What Sourcework does promise:

- Anything it recorded can be traced to words you actually wrote.
- It won't quietly drop a requirement it already recorded.

To see every item, the quotation behind it, and any items it's unsure about, choose **Show conversation memory** from the command palette (⌘K).

Your original messages are never changed, deleted or rewritten. They stay in the conversation, stay searchable, and the chat can look back through them when a question needs it. If you edit or delete a message, anything recorded from it stops being quoted.

`/compact` folds older messages into a summary on demand. **Continue in new chat** in a conversation's menu starts a fresh conversation from a summary of the current one.

### Can I keep work and personal material apart?

Yes, with spaces. Create them from the **Spaces** panel in the sidebar. A conversation in a space searches only the documents in that space.

### Can I chat about a folder of code?

Yes, in Explorer (⌘6). Choose a folder and it stays open as the scope until you close it. On the left you browse the files in a read-only viewer. On the right is a chat that can list, read and search the files in that folder, and that points at the exact lines it's talking about. Click a reference to open the file at those lines.

Explorer never changes your files. Its search index lives in Sourcework's app data, not in the folder.

### Why did a quiz answer lose points?

Open the result. A choice answer says which option you picked, which is right, and why yours isn't. A written answer has a **Why this lost points** panel with the grader's summary, your own words that it rests on (highlighted and numbered), what was missing for each criterion and what full credit includes. A grade the model can't explain is shown as **Couldn't grade yet**, never as wrong. If you still disagree, choose **I think I was right** for a fresh grade.

### Can I use my own models?

Yes:

- Download models from the catalog in **Settings → Models & AI → Catalog**.
- Point Sourcework at folders of `.gguf` files under **External model folders** on the same page.
- Connect a `llama-server`, Ollama, or OpenAI-compatible server in **Settings → Models & AI → Connections**.
- Use OpenAI, Anthropic, or Google Gemini with your own API key.

Each local or connected model can take one or more roles in **Settings → Models & AI → Models & Roles**: Chat, Utility (a small fast model for query planning and routing), Embedding, Learning, or Verifier.

### Does it support OCR?

Yes, for scanned PDF pages on macOS. Download the OCR model (PaddleOCR-VL, about 1.8 GB) from **Settings → Models & AI → Catalog**, then import the PDF. The pages are read on your computer.

Without the model, and on Windows and Linux, pages that are only images are skipped and the rest of the document is imported; a PDF that is all scans fails to import. Run those scans through an OCR tool before importing them. Image files can't be imported on any system.

### Can I get my notes as plain files?

Yes. Turn on **Mirror notes to disk** in **Settings → Storage & Backups → Vault**, and Sourcework writes your notes as Markdown files in `~/Sourcework` (or a folder you choose). **Watch for external edits** brings changes you make in other editors back into Sourcework.

### Does it support languages other than English?

Sourcework stores and displays any Unicode text. Searching by meaning uses **Qwen3 Embedding 0.6B** by default on every machine, which is multilingual.

Keyword search handles English word forms (for example "running" matches "run"). Other languages are matched on the words as written.

---

## Moving from Lattice

### Is Sourcework the same app as Lattice?

Yes, Sourcework is Lattice's new name. Your library, chats, settings and downloaded models come with you; there is nothing to export or import.

1. Quit Lattice.
2. Install Sourcework and open it. The first start can take a little longer while it updates your library.
3. Check that your documents, notes and chats are there.
4. Remove Lattice (below), and don't open it again: it can't see the updated library and would start with an empty one.

### How do I remove the old Lattice app?

Remove only the app, never its data folders.

- **Windows:** open **Settings → Apps → Installed apps**, find **Lattice**, and click **Uninstall**. **Leave "Delete the application data" unticked**, or you could erase your library.
- **macOS:** drag **Lattice** from **Applications** to the Trash. If you installed it with Homebrew, `brew upgrade` replaces it with Sourcework for you. Don't use `--zap`: it deletes your library.
- **Ubuntu:** run `sudo apt remove lattice`.

### Will Sourcework open a library from an old version of Lattice?

Yes, if it was made on or after 16 September 2026. Sourcework copies the library to `backups/` in its data folder before it changes anything:

- `before-first-update.db` or `before-sourcework-names.db` is your library as it was before the update.
- `before-conversion.db` is a library from 16 to 20 September 2026. Those need converting to a newer format, which Sourcework does at the first start.

You can delete these copies once you're happy that everything is there.

Sourcework can't open libraries from before 16 September 2026 yet. It says so and leaves the library alone. Please [open an issue](https://github.com/J-Reed700/sourcework/issues) if you have one.

---

## Backups, export and sync

### Does it sync across devices?

No. Don't put Sourcework's data folder inside Dropbox, iCloud Drive, OneDrive or Google Drive. Sync apps copy the database while Sourcework is writing to it, which can corrupt it. If the data folder is inside a synced folder, Sourcework warns you in **Settings → Storage & Backups → Vault**. To keep a copy off your computer, use off-device backup.

### How do I protect my library if my drive fails?

Turn on off-device backup in **Settings → Storage & Backups → Vault**:

1. Click **Set up encrypted backup**.
2. Write down the 24-word recovery code Sourcework shows you, and confirm three of the words. The recovery code is the only way back in if you forget your passphrase. Sourcework can't reset it.
3. Optionally set a passphrase.
4. Choose a folder: one your cloud storage app syncs, a NAS, or a USB drive.

Sourcework then writes one encrypted `.sourcework-backup` file about once a day while it's running, into a `Sourcework Backups` folder inside the folder you chose. **Back up now** writes one immediately. It keeps the newest five archives, and you can change that with **Archives to keep**.

Each archive contains:

- your database: notes, journal, conversations, references, flashcards and Studio work
- the files you imported
- your mirrored notes folder
- your settings

Search indexes are left out and rebuilt after a restore.

**To restore**, choose **Restore from file** and enter the archive's passphrase or recovery code. On a new computer, set up off-device backup first: **Restore from file** appears once it's set up. If the archive is still only in the cloud, open it in your sync app so it downloads, then retry.

The **Backups** list on the same page is different. **Back up now** there saves a copy of the database only, inside Sourcework's app data folder. It protects against mistakes, not against losing the drive.

### Can I export my data?

- **Conversations and journals:** Markdown or JSON, from **Export** in **Settings → Storage & Backups → Vault**. Files go to the `exports/` folder in Sourcework's app data.
- **One conversation:** **Copy as Markdown** in its menu.
- **Notes as files:** turn on **Mirror notes to disk** (see above).
- **Settings:** **Export** and **Import** at the bottom of the Settings sidebar save and load a JSON file.
- **Everything:** an off-device backup archive.

### Can I import from Evernote, Notion, OneNote or Obsidian?

There are no direct importers. Export from the other app to Markdown, HTML, PDF or Word (`.docx`), then import the files on the Import page (⌘I) or with **Add folder** in the command palette (⌘K).

---

## Limits and performance

### What's the largest file I can import?

Documents can be up to 50 MB. Audio recordings can be up to 200 MB and two
hours long. Larger files are rejected; split them or save a smaller copy.

### How many documents can it handle?

There's no fixed limit. Indexing time and disk use grow with your library.

### Why is chat slow on my computer?

Local models are fastest on a GPU: Metal on Apple Silicon, Vulkan on Windows and Linux. Without one, Sourcework runs the model on the CPU, which is much slower. Use a smaller chat model, or run a llama.cpp server on a faster machine and point Sourcework at it. See [Chat is slow](troubleshooting.md#chat-is-slow).

### Does Sourcework watch folders for new files?

Yes. Add a folder under **Watched folders** in **Settings → Search & Indexing → Indexing**, and keep **Auto-index new files** on. Sourcework imports the supported files already in the folder and its subfolders, then new ones as they appear. Files added while Sourcework was closed are imported the next time it starts. Exclude patterns on the same page apply.

When you edit a file, Sourcework updates its document and keeps the document's name, tags and spaces. Deleting a file from the folder leaves its document in your library. If you remove a document from your library, its file isn't imported again, even after an edit.

Explorer is different: while a folder is open there, its index is updated as its files change.

---

## Technical

### What's it built with?

Tauri 2, with a Rust backend and a React and TypeScript interface. Data is stored in SQLite (`sourcework.db`), with SQLite full-text search for keywords and a USearch vector index for meaning.

### Which AI components does it use?

- **Chat:** GGUF models run by a llama.cpp `llama-server` engine that ships inside Sourcework. The engine runs on your computer and is reachable only from it. It can also use a llama.cpp or Ollama server, OpenAI, Anthropic or Google Gemini.
- **Embeddings:** Qwen3 Embedding 0.6B (GGUF), run locally by the same bundled llama.cpp engine.
- **Optional:** a reranker model that rescores search results, and Whisper models for transcribing audio.

### Do I need to install Python, Ollama or anything else?

No. Everything Sourcework needs ships with it. Ollama and external llama.cpp servers are optional.

### Is there an API, CLI or browser extension?

The desktop application exposes no supported public API or command-line tool,
and it has no plugin system or browser extension. The repository contains a
disconnected `/v1/sync` HTTP service scaffold for development, but the desktop
application does not call it and it is not a supported third-party interface;
see [API and IPC versioning](../architecture/API_VERSIONING.md). Chat can call HTTP endpoints
you add as custom tools in **Settings → Models & AI → Tools**. See
[Advanced Features](advanced-features.md#custom-tools).

---

## Getting help

- [Troubleshooting](troubleshooting.md): fixes for common problems, and how to report a bug
- [Error Messages and Codes](error-codes.md): what an error code means
- [User Manual](user-manual.md): how each part of Sourcework works

Sourcework keeps a log of recent errors in **Settings → System → Logs**, and you can export it to attach to a bug report.
