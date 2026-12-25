# Changelog

## Unreleased

The AI changes the whole look of a store: ready designs, every setting, the order of the blocks, banners.

- **Settings of the design by words.** `horoshop_admin_design_options` finds one of 418 settings («колір кнопки купити») with its value now and the allowed values. `horoshop_admin_design_set` takes full paths in `values`
- **Blocks of the pages.** `horoshop_admin_design_blocks` shows what stands where, on a computer and on a phone. `horoshop_admin_design_block_move` moves, hides and shows a block
- **Ready designs.** `horoshop_admin_design_gallery` searches more than 400 designs of Horoshop, `horoshop_admin_design_apply` puts one on. The banners of the store stay. A take-back returns the settings and the banners
- **Banners.** `horoshop_admin_banners` shows the places and what is in them. `horoshop_admin_banner_create` and `horoshop_admin_banner_update` write texts and buttons over a picture or a colour, the order, the pages, the line over the header. `horoshop_admin_banner_place_set` makes a row for 2, 3 or 4 banners

Fixed:

- **A busy store.** Horoshop answers «too many requests» when many of them come at once, and the call failed. Now the server waits for some seconds and repeats
- **The take-back of a design change** returns only what this change touched. Before, it could also undo a later change in the same list of blocks

## 0.2.0

You choose what each AI may do: in the whole store, in a section or with one tool. For example, an agent that does everything but never changes an order:

```bash
horoshop-mcp agent support full,orders:read
horoshop-mcp connect --agent support
```

- **Five levels**: `off`, `read`, `write-only`, `write` (changes, deletes nothing), `full` (also deletes)
- **Three places**: the whole store, a section (`orders:read`), a tool (`admin_order_update:off`, `*_delete:off`)
- **Agents.** Each AI works under its own name with its own rights: `--agent support`
- **A page with all the rights**: `horoshop-mcp agents`. The same in a terminal: `horoshop-mcp agent` and `horoshop-mcp access`
- A new rule works from the next call. To give more rights, a person answers yes in a terminal
- The AI does not see a closed tool. The tools for any record follow the same rules
- **The page of `horoshop-mcp login` and Claude Desktop ask** what the AI may do
- **The payment method of an order** can be changed: `paymentType` in `horoshop_admin_order_update`

Fixed:

- **Banners stay on after a take-back of a design change.** In 0.1.0 `horoshop_admin_design_rollback` used the take-back of the admin panel. It switches every banner off and adds empty ones. Now this server writes the old values back by itself. If you used this tool in 0.1.0, check your banners
- **A warning about photos.** Horoshop deletes the old photos of a product when an import brings new ones. The plan now says so, and the level `write` does not do it
- An id cannot open another section of the admin panel, and a change of one record cannot move to another
- The three tools that can run every operation now say that they can delete. AI programs ask a person by this mark

A store that you added before keeps all rights (`full`). To limit it: `horoshop-mcp access <store> read`. [How the rights work](https://github.com/iliyalazarevwork-art/horoshop-mcp#what-the-ai-may-do).

### Install or update

**Claude Desktop**: download `horoshop-mcp.mcpb` below and open it. It is one file for macOS and Windows.

**macOS and Linux**:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

**Windows**, in PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

Then restart the AI program. The guide for 24 programs: [English](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/install.md), [Українською](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/install.uk.md).

## 0.1.0

The first release: more than 120 operations of a [Horoshop](https://horoshop.ua/) store for Claude, Cursor, Codex and other AI programs.

- Orders, products, categories, SEO, redirects, marketplace feeds, design and settings
- A plan before a change, a second read after it
- One program without Node.js and Python. It starts in 5 ms

### Install

**Claude Desktop**: download `horoshop-mcp.mcpb` below and open it. It is one file for macOS and Windows.

**macOS and Linux**:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

**Windows**, in PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

The guide for 24 programs: [English](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/install.md), [Українською](https://github.com/iliyalazarevwork-art/horoshop-mcp/blob/main/docs/install.uk.md).
