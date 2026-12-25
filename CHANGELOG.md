# Changelog

## 0.2.0

You choose what the AI may do in your store: only read, or read and change, for the whole store or for a part of it.

- **Levels and sections.** `off`, `read` or `write` for orders, customers, products, content, design and settings. For example `write,orders:off,customers:off`
- **One command.** `horoshop-mcp access` shows the access and changes it. To give the AI more, a person must answer yes in a terminal
- **The page of `horoshop-mcp login` asks** what the AI may do
- **One AI program can have less than the others**: `--access read`. Claude Desktop has a field for it
- A closed section disappears from the list of tools and from the search
- **The payment method of an order** can be changed: `paymentType` in `horoshop_admin_order_update`
- The three tools that can run every operation now say that they can delete. AI programs ask a person by this mark
- An id cannot open another section of the admin panel, and a change of one record cannot move to another

A store that you added before keeps the access `write`. To limit it: `horoshop-mcp access <store> read`. [How the access works](https://github.com/iliyalazarevwork-art/horoshop-mcp#what-the-ai-may-do).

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
