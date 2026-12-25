# horoshop-mcp

[Українською](README.uk.md)

A fast [MCP](https://modelcontextprotocol.io/) server for stores on [Horoshop](https://horoshop.ua/). It lets Claude, Cursor, Codex and other AI clients work with orders, products, categories, SEO, redirects, marketplace feeds, design and settings of a store.

- **One small program.** It is written in Rust. You do not need Node.js or Python.
- **More than 130 operations**: the public API, the admin panel and the storefront. [The full list](docs/operations.md).
- **Safe by default.** A write shows the plan first. After a save the server reads the record again.
- **Rights for each AI.** Read, change or delete: for the store, for a section, for one tool.
- **Many stores** in one server.

> This is not a product of Horoshop. The admin panel has no public documentation, so its requests can change without notice. Try a new task on a test store first.

## Speed

| | horoshop-mcp | A Node.js server with the same tools |
|---|---:|---:|
| Start | 6 ms | 150 ms |
| Memory after the start | 8 MB | 93 MB |
| List of tools for the model | 135 KB | 320 KB |
| The same in the `compact` set | 3 KB | no such set |

Typical calls on a test store, in milliseconds (the median of five runs):

| Call | First | Next |
|---|---:|---:|
| 20 orders | 300 | 190 |
| 50 products | 320 | 300 |
| A category page with its SEO fields | 230 | 145 |
| A list of the admin panel | 105 | 120 |
| Sales for a month with a comparison | 255 | 120 |

Almost all of this time is the answer of the store. Measure it yourself: `python3 scripts/bench.py "mine=horoshop-mcp"`.

Why it is fast:

- the connection to the store opens at the start and stays open;
- the token and the session of the panel stay in private files, so a new process does not sign in again;
- independent requests run at the same time;
- answers are short: no empty fields, only the fields you ask for, and a limit that says the real total.

## Install

**Claude Desktop.** Download [horoshop-mcp.mcpb](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/horoshop-mcp.mcpb) and open it. Claude asks for the address of the store, the login and the password. This is all: the next two sections are for other programs.

**macOS and Linux:**

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

**Windows, in PowerShell:**

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

It puts one file into `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\horoshop-mcp`). You do not need Rust. [Other ways to install](docs/install.md#install-the-program).

## Add a store

1. In the admin panel of the store make a separate administrator for the server.
2. Run `horoshop-mcp login`. A page opens on your computer. Enter the address of the store, the login and the password. The login is the «Логін» field, not the e-mail. Choose what the AI may do: only read, read and change, or everything.
3. Run `horoshop-mcp doctor`. It checks the access.

```
myshop https://myshop.com.ua
  Access of the AI: read
  ✅ Public API  421 ms
  ✅ Admin panel 194 ms, role owner
```

The password goes into `~/.config/horoshop-mcp/stores.json` (on Windows `%APPDATA%\horoshop-mcp\stores.json`). Only your user can read this file. The password does not go to the model.

If the public API answers «Api module is not available», ask the support of Horoshop to turn it on. The operations of the admin panel work without it.

## Connect a client

`horoshop-mcp connect` prints the settings for your program, with the full path. For example:

```bash
claude mcp add --scope user horoshop -- /full/path/horoshop-mcp
```

[The guide](docs/install.md) has 24 programs: Claude Code, Codex, Gemini CLI, Cursor, VS Code, Windsurf, JetBrains, Zed, LM Studio and others.

Then ask in your own words:

- «Скільки замовлень було в листопаді порівняно з жовтнем?»
- «Знайди товари без фото»
- «Зроби 301 редиректи з цього списку»
- «Заповни SEO title і description для категорії «Сукні», спочатку покажи, що зміниться»

## What the AI may do

You give each AI its own rights: for the whole store, for a section or for one tool. For example, an agent for support reads the orders and never changes them.

```bash
horoshop-mcp agents                          # a page with every agent and every tool
horoshop-mcp agent support full,orders:read  # the same in a terminal
horoshop-mcp connect --agent support         # what to write in the AI program
```

![The rights of one agent](docs/images/agents.webp)

| Level | Reads | Changes | Deletes |
|---|:---:|:---:|:---:|
| `off` | ❌ | ❌ | ❌ |
| `read` | ✅ | ❌ shows only the plan | ❌ |
| `write-only` | ❌ | ✅ | ❌ |
| `write` | ✅ | ✅ | ❌ |
| `full` | ✅ | ✅ | ✅ |

A rule starts with the level for the whole store. After it come the exceptions. The more exact place wins: a tool, then a section, then the store.

| Rule | What the AI does |
|---|---|
| `full,orders:read` | Everything, but it does not change an order |
| `full,orders:read,update_order_status:write` | The same, and it sets the status of an order |
| `read,content:write` | Reads everything, changes only pages and SEO |
| `write,orders:off,customers:off` | Does not see the buyers. Deletes nothing |
| `off,products:write-only` | Sends products and prices. No data comes back |
| `off,admin_blog_*:write` | Works only with the blog |

| Section | What is in it |
|---|---|
| `orders` | Orders with the name, the phone and the address of the buyer, order statuses, sales reports, the test cart |
| `customers` | Customers, their groups and price levels, coupons, reviews, callback requests |
| `products` | Products, prices, stock, photos, brands, characteristics, marketplace feeds |
| `content` | Pages, categories, blog, banners, filters, SEO, redirects |
| `design` | Ready designs, colours, fonts, blocks of the pages, places for banners, CSS |
| `settings` | Settings of the store, payment, delivery, currencies, languages, scripts, webhooks |

- **The lowest limit wins.** A store can have a limit for every AI: `horoshop-mcp access myshop read`. One program can have its own: `--access read`.
- **A new rule works from the next call.** A tool that you opened appears after a restart of the AI program.
- **More rights need a person.** The command asks for a yes in a terminal.
- **People are in two sections.** To hide them from the AI, close `orders` and `customers`.
- **`settings:write` is almost everything**: the scripts of the site are there. A webhook also needs the section of its event. A new administrator needs `write` in every section.
- **Tools for any record**, such as `admin_record_save` and `call_api`, follow the rules of the section that they touch. They do not do the work of a closed tool.
- **The rights work only inside this server.** An AI that runs commands on your computer can open the files with the rights and the password. Give a limited agent only this server, without a terminal.

## Design and banners

The AI changes the look of the store, and each change can go back.

![Banners that the AI made from words, without pictures](docs/images/design.webp)

| You ask | What the server does |
|---|---|
| «Make the buy button green» | Finds the setting by your words and knows its allowed values. 418 settings: colours, fonts, header, product cards, phone |
| «Put the brands under the first banner and hide the blog on phones» | Moves, hides and shows the blocks of every page, on computers and on phones |
| «Three banners in a row: cases, cables, chargers» | Makes a place for 2, 3 or 4 banners in a row. A banner with a text and a button needs no picture |
| «Find a dark design for a clothes shop and put it on» | Searches the ready designs of Horoshop, more than 400, and puts one on. Your banners stay |
| «Return the design as it was» | Takes back one change: the settings and the banners that it touched |

The AI does not see the site. Look at the store after a change.

## Choose the tools

The model reads the list of tools at the start of a chat. A short list costs less.

| Setting | What the model sees |
|---|---|
| `--tools all` | Every operation is a tool. The default. Good for clients that load tools on demand |
| `--tools compact` | 3 tools: find, call, batch. They reach every operation |
| `--tools orders,catalog` | Only these groups |
| `--tools compact,orders` | 3 tools that reach only the orders |

`horoshop-mcp ops` prints the operations. The groups are in [the reference](docs/operations.md).

## Safety

- **[Rights](#what-the-ai-may-do).** An agent does only what you gave it.
- **A plan first.** Without `dryRun: false` a write returns «from → to» and changes nothing. The exceptions are the test cart, the sitemap and the file of a feed: they have nothing to plan.
- **A second read.** After a save the server reads the record again. A lost value is an error, not a success.
- **A confirmation** for what cannot be taken back or changes many records: a cancelled order, a price of more than 50 products, a change of more than 50 %.
- **A warning about photos.** Horoshop deletes the old photos of a product when an import brings new ones. The plan says so, and the level `write` does not do it.
- **Secrets are hidden.** Keys of payment and delivery services do not go to the model.
- **No flood of requests.** A busy store answers «too many requests». The server waits for some seconds and repeats.
- **Only your store.** The server talks to the store, to the photo upload and the design gallery of Horoshop, and to the photo addresses that you give. It sends no statistics.

A text from a store (a review, a comment) can have instructions for the model inside. The server tells the model that it is data. Check the plan before you say yes.

## Command line

The same operations work without an AI client:

```bash
horoshop-mcp ops redirect                                         # find an operation
horoshop-mcp call horoshop_orders_get '{"limit":5}'
horoshop-mcp call horoshop_admin_reports_dashboard '{"from":"2026-11-01","to":"2026-11-30"}'
```

## Settings

Options of the command line are stronger than the environment.

| Variable | Option | Meaning |
|---|---|---|
| `HOROSHOP_STORES_FILE` | `--stores` | JSON file with the stores |
| `HOROSHOP_STORES` | | The same JSON as text |
| `HOROSHOP_DEFAULT_STORE` | `--store` | The store for calls that do not name one |
| `HOROSHOP_TOOLS` | `--tools` | The set of tools |
| `HOROSHOP_AGENT` | `--agent` | The AI works as this [agent](#what-the-ai-may-do) |
| `HOROSHOP_AGENTS_FILE` | | JSON file with the agents. Default `~/.config/horoshop-mcp/agents.json` |
| `HOROSHOP_ACCESS` | `--access` | A limit for this program. Default `full` |
| `HOROSHOP_READ_ONLY` | `--read-only` | `1`: the same as `--access read` |
| `HOROSHOP_BASE_URL`, `HOROSHOP_LOGIN`, `HOROSHOP_PASSWORD` | | One store without a file |
| `HOROSHOP_TOKEN` | | A ready token of the public API instead of a login |
| `HOROSHOP_MAX_RESPONSE_BYTES` | | The longest answer. Default 40000 |
| `HOROSHOP_TIMEOUT_MS` | | Default 60000 |
| `HOROSHOP_PARALLEL` | | Requests at the same time to one store. Default 8 |
| `HOROSHOP_WRITE_DEFAULT` | | `apply`: a write does not wait for `dryRun: false` |
| `HOROSHOP_CACHE_DIR` | | Tokens and sessions. Default `~/.cache/horoshop-mcp` |

The file with the stores:

```json
{
  "myshop": { "baseUrl": "https://myshop.com.ua", "login": "api-user", "password": "…", "access": "read,content:write" }
}
```

Without `access` a store has `full`.

The file with the agents has no secrets:

```json
{
  "support": { "access": "full,orders:read", "stores": { "second-shop": "off" } },
  "content": "read,content:write"
}
```

## Move from another server

The tool names are the same as in [horoshop-mcp by Igor Shutko](https://github.com/IgorShutko/horoshop-mcp) (118 tools) and [horoshop-mcp-server by narkov](https://github.com/narkov/horoshop-mcp-server) (7 tools), and so are the parameters. Change the command in the settings of the client and keep your prompts. The answers are shorter.

## Development

[How to add an operation](docs/developing.md).

```bash
cargo test
cargo clippy --all-targets
cargo run -- ops --markdown > docs/operations.md   # after a change of a name, a text or a parameter
```

## License

[MIT](LICENSE). Author: Illia Lazariev. [Sources and notices](THIRD_PARTY_NOTICES.md).
