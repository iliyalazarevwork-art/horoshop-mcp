# How to add an operation

An operation is data: a name, a text, the parameters and one async function. One list (`src/ops/mod.rs`, `MODULES`) feeds the MCP tools, the search, the batch, the command line and the documentation. You never touch those parts.

```
src/ops/<module>.rs   operations            uses  Ctx, Args
src/admin/            the admin panel       forms, lists, pages, languages, templates, widgets
src/api.rs            the public API        token, limits, errors
src/html.rs           a fast HTML scanner   tags, text, attributes
src/schema.rs         parameter types       checks the arguments before your function runs
src/hub.rs            the only door         store, access, dryRun default, pick
src/access.rs         what the AI may do    levels, sections of a store, the rule as text
src/agents.rs         who sets the limits   the program, the agent, the store
src/ops/design_options.json   the settings of the design editor: path, kind, names (uk, ru, en), values, more words for the search
src/rules_page.rs     `horoshop-mcp agents` the page with the rights, names of tools in src/ops/uk.rs
```

## The pattern

```rust
use super::{Ctx, Op};
use crate::admin::Edit;
use crate::admin::kinds;
use crate::error::{Result, bad_args, not_found};
use crate::op;
use crate::schema::{Args, DRY, LANG, T, opt, req};
use serde_json::{Value, json};

const GROUP: &str = "content";

pub const OPS: &[Op] = &[
    op!(Write "horoshop_admin_brand_title_set", "Rename a brand",
        "One or two sentences: what it does and the trap that a caller cannot guess.",
        "перейменувати бренд переименовать",          // words of people, Ukrainian and Russian, for the search
        [req("id", T::Id, "Brand id"), req("title", T::Str, "New title"), opt("lang", LANG, "Default: the main language"), DRY],
        brand_title_set),
];

async fn brand_title_set(c: &Ctx, a: &Args) -> Result<Value> {
    let mut e = Edit::default();
    e.named("title", "names[i18n][3][title]", a.need("title")?);
    let t = c.admin().target(kinds::find("brands")?, a.need("id")?, None).await?;
    c.admin().edit(&t, &e, a.dry()).await          // plan, save, second read, report
}
```

`op!(Read|Write|Destructive|Delete "name", "Title", "about", "words", [params], function)`. `Read` changes nothing and has no `DRY`. `Write` changes data. `Destructive` changes many records, or nobody can take it back. `Delete` removes records for good. All three have `DRY`. Then add `your_module::OPS` to `MODULES`, `pub mod your_module;`, and the Ukrainian name of the operation to `src/ops/uk.rs`.

Parameter types: `T::Str, Int, Num, Bool, Id, Any, Map, Enum(&["a"]), IntEnum(&[0,1]), List(&T::Str), Many(&T::Int)` (one value or a list), `Obj(PARAMS)`. The check is done before your function: unknown names, missing names and wrong types never reach you. An `Id` arrives as text.

`Args`: `need("x")?` (required text or id), `str`, `int`, `num`, `bool` (all `Option`), `flag("x")` (true only when given), `list`, `strs`, `obj`, `map`, `has`, `get`, `dry()`.

## Helpers. Use them, do not write a second one

| Need | Call |
|---|---|
| Public API | `c.api("orders/get", json!({…})).await?` gives `response` |
| Read a form | `c.admin().form(&target).await?` then `form.get(name)`, `show`, `label`, `select_of`, `names`, `knows` |
| Change a record | `Edit` + `c.admin().edit(&target, &edit, dry)`: plan «from → to», save, second read, error `not_saved` with details |
| Create a record | `c.admin().create(kind, parent, &edit, dry)`: the answer has `id` |
| Address of a record | `c.admin().target(kinds::find("banners")?, id, parent)`; a settings page: `Target { url: Some("/adminLegacy/utils/…php".into()), ..Target::default() }` |
| A list | `c.admin().list(&Query::all(handler).under(parent).text("Назва", "abc").first(50)).await?` gives `rows`, `total`, `headers` |
| Rows as JSON | `grid::to_json(&l.rows, &l.headers)` |
| Change cells of a list | `c.admin().grid_update(handler, &rows)`; delete rows: `grid_delete` |
| Pages and categories | `c.admin().page_by("Каталог / Одяг" or "1060").await?`, `c.admin().pages()` |
| New page address | `c.admin().slug(wanted, PAGE_ADDRESS, record_id_or_0, parent_page_id)` gives `slug` and `parent`: set both `names[name][slug]` and `names[name][parent]` |
| Languages | `c.admin().languages()`, `lost_languages(&["ru"])` (a warning text), `schema::lang_index("ua")?` = 3 |
| Product templates | `c.admin().template(id)`, `template_of(category_id)` |
| Panel page as text | `c.admin().page("/adminLegacy/…").await?` |
| JSON endpoints | `c.admin().get_json(path)`, `post_json(path, &body)`, `post_form(path, &[("load", "x")])` give `Ajax`; `.done("What failed")?` turns a bad status into an error with the words of the panel |
| `/core-api/admin/…` | `c.admin().core(Req::get_json(path)).await?` gives the payload |
| `/_widget/…` | `c.admin().widget(path, &fields, repeat)`; `repeat: true` only when a second request does no harm (update, delete, read), never for create |
| CSRF header | `Req::post_form(path, &f).header("x-csrf-token", c.admin().csrf().await?)` |
| Before `/priceListImport/*` and `/marketplace-integration/*` | `c.admin().warm_up().await?` |
| HTML | `html::tags(src)`, `html::inner(src, &tag)`, `html::text(html)`, `html::js_string(src, "NAME")` |
| Short answers | `c.lean(&mut records)` drops the empty fields when the caller did not name the fields |
| Rare facts | `c.store().memo.fact("key", DAY, async { … }).await?` keeps an answer on the disk |
| Errors | `bad_args`, `not_found`, `rejected`, `unexpected`, `needs_confirm`, each with `.hint("what to do")` |
| Secrets | `records::is_secret(name)`, `records::masked(value)` |

## Rules

1. **A tool of another server keeps its contract** (THIRD_PARTY_NOTICES.md): same tool name, same parameter names, same meaning. You may add parameters. You may drop `verbose` only when it has nothing to do.
2. **A write tells the truth.** A dry run shows «from → to». After a real write the code reads the data again and compares. A lost value is an error or `notSaved`, never a silent success. When the data cannot be read again, say so in the answer.
3. **Fast.** Independent requests run together: `tokio::join!`, `futures_util::future::join_all`. No sleep without a reason. No request «just in case». Read only what the answer needs.
4. **Short.** An answer has what the model asked for, not a report about how the panel works. No long notes. A warning is one sentence. Lists have a `limit` and a `total`.
5. **Texts are English, simple and short.** `about`: up to 300 characters, facts that change the call. Parameters: a few words. Values of the panel (labels) stay in Ukrainian. No dates, no versions, no numbers from measurements. `README.md`, `CHANGELOG.md` and the pages of `docs/` are in Ukrainian, all but this one: owners of stores read them. The README stays short: the quick start comes first, the details live in `docs/`.
6. **Code**: English, small functions, guard clauses first, no `unwrap()` outside tests, no `unsafe`, no new dependencies, no copy of a helper. Comments say why, not what. `cargo fmt` sets the form.
7. **Do not copy text or code of another server.** Read it for facts about the panel: addresses, field names, traps. Write your own.
8. Pure parts (parsers, plans, checks) have unit tests on small samples in the same file. A test checks what a person gets.
9. **The rights have no way around them.** The hub checks each call before your function runs. The operation only says what it needs:
   - the section: its group gives it (`access::of_group`). `.touches(&[…])` for another one, `.reach(function, all)` when the arguments decide it, as in `records.rs`;
   - the right: `Read` reads, `Write` and `Destructive` change, `Delete` deletes. `.need(function, most)` when the arguments decide it;
   - `c.may(Level::DELETE, "What goes away")?` before the write, when only the content of a call shows it: `catalog_import` takes products from a file.

   A value of the model goes into an address only through `query_encode`.
10. Ids, prices, statuses: check what the panel really gives, on a test store. Notes of other people can be wrong or old.

## Check

```bash
cargo clippy --all-targets
cargo test
cargo build
target/debug/horoshop-mcp call horoshop_admin_list '{"entity":"brands","limit":3}'
cargo run -- ops --markdown > docs/operations.md            # the reference; a test compares it with the code
```

A debug build can also send any request to the store, with the session and the headers of the server:

```bash
target/debug/horoshop-mcp raw GET '/adminLegacy/…'
target/debug/horoshop-mcp raw POST /path k=v k=v            # a form post
target/debug/horoshop-mcp raw CSRF /_widget/…/ k=v          # a form post with the CSRF token
target/debug/horoshop-mcp raw JSON /path '{…}'
target/debug/horoshop-mcp raw API orders/get '{"limit":1}'  # the public API
```

Each operation runs on a test store: a read, a dry run, a real write, a second read, and then the old value goes back. Read the old value before you write. Records that you create have `zz-mcp-<group>` in the title and are deleted at the end.

`scripts/bench.py` measures the start, the list of tools and six reads.

## How to release

1. Set the version in `Cargo.toml`, run `cargo check`, and write in `CHANGELOG.md` under `## <version>` what changed.
2. Run two workflows by hand. «Release» builds and checks every file and publishes nothing. «Install guide» runs the commands of `README.md` and `docs/install.md` in the real programs, on Linux, macOS and Windows.
3. `git tag v<version>`, then `git push origin v<version>`. The workflow «Release» publishes the files with the notes from the changelog.

Sometimes GitHub has no free Mac and cancels that job after 15 minutes. Nothing is published then. Run `gh run rerun <id> --failed`: the finished programs stay, only the rest runs again.
