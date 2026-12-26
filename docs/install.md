# Як встановити

Спочатку створіть в адмінці магазину окремого адміністратора для сервера. Серверу потрібні його логін і пароль.

- [Claude Desktop](#claude-desktop): один файл, без термінала
- [Встановіть програму](#встановіть-програму): одна команда для всіх інших ШІ-програм
- [Програми з командою](#програми-з-командою): Claude Code, Codex, Gemini CLI, Qwen Code, OpenCode, Cline CLI, GitHub Copilot CLI
- [Програми з файлом JSON](#програми-з-файлом-json): Cursor, VS Code, Windsurf, Kiro, Warp, LM Studio, Cline, JetBrains та інші
- [Програми зі своїм форматом](#програми-зі-своїм-форматом): Zed, Kilo Code, Goose, Hermes, Amp, Crush
- [Агенти зі своїми правами](#агенти-зі-своїми-правами)
- [Якщо щось не працює](#якщо-щось-не-працює)
- [Оновлення і видалення](#оновлення-і-видалення)

## Claude Desktop

1. Завантажте [horoshop-mcp.mcpb](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/horoshop-mcp.mcpb). Це один файл для macOS і Windows.
2. Відкрийте його подвійним кліком. Або в Claude відкрийте Settings, Desktop app, Manage біля Extensions і перетягніть файл на сторінку.
3. Натисніть Install. Введіть адресу магазину, логін і пароль.

Щоб змінити їх пізніше, відкрийте ту саму сторінку і натисніть на розширення.

Claude тримає пароль у захищеному сховищі системи: Keychain на macOS, Credential Manager у Windows.

Два поля вирішують, що може робити Claude. «Тільки читати» забороняє будь-які зміни в магазині. У «Точні права» пишуть правило. Наприклад, з `full,orders:read` Claude робить усе, але замовлень не змінює. [Усі рівні, розділи й інструменти](../README.md#що-може-робити-ші).

Одне розширення працює з одним магазином. Для кількох магазинів [встановіть програму](#встановіть-програму) і візьміть [файл JSON](#програми-з-файлом-json).

<a id="install-the-program"></a>

## Встановіть програму

macOS і Linux:

```bash
curl -fsSL https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.sh | sh
```

Windows, у PowerShell:

```powershell
irm https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest/download/install.ps1 | iex
```

Команда кладе один файл у `~/.local/bin` (Windows: `%LOCALAPPDATA%\Programs\horoshop-mcp`) і більше нічого не змінює. Скрипт можна спершу прочитати: [install.sh](../packaging/install.sh), [install.ps1](../packaging/install.ps1).

Далі дві команди:

```bash
horoshop-mcp login
horoshop-mcp connect
```

Перша відкриє сторінку на вашому компʼютері. Там ви вкажете магазин, логін, пароль і що може робити ШІ. Друга покаже налаштування для вашої ШІ-програми, вже з повним шляхом.

Інші способи: візьміть архів для своєї системи з [останнього релізу](https://github.com/iliyalazarevwork-art/horoshop-mcp/releases/latest) або зберіть програму самі, з [Rust](https://rustup.rs/) це близько трьох хвилин:

```bash
cargo install --locked --git https://github.com/iliyalazarevwork-art/horoshop-mcp
```

## Повний шлях і короткий список інструментів

У прикладах нижче є дві спільні речі.

- **`/full/path/horoshop-mcp`**: поставте свій шлях, його покаже `horoshop-mcp connect`. Програма з графічним інтерфейсом не бачить деяких папок, які бачить термінал, тож коротка назва часто не працює. У JSON на Windows кожен `\` пишеться як `\\`.
- **`--tools compact`**: модель бачить 3 інструменти, через які доступна кожна операція. Без цього модель отримує на початку кожного чату весь список, понад 130 інструментів. Claude підвантажує інструменти за потреби, йому ця опція не потрібна. Інші програми з нею працюють швидше і дешевше.

## Програми з командою

Виконайте один рядок у терміналі:

```bash
claude mcp add --scope user horoshop -- /full/path/horoshop-mcp
codex mcp add horoshop -- /full/path/horoshop-mcp --tools compact
gemini mcp add --scope user horoshop /full/path/horoshop-mcp -- --tools compact
qwen mcp add --scope user horoshop /full/path/horoshop-mcp -- --tools compact
opencode mcp add horoshop -- /full/path/horoshop-mcp --tools compact
cline mcp add horoshop --yes -- /full/path/horoshop-mcp --tools compact
copilot mcp add horoshop -- /full/path/horoshop-mcp --tools compact
```

Це, у тому самому порядку: [Claude Code](https://code.claude.com/docs/en/mcp), [Codex](https://developers.openai.com/codex/mcp), [Gemini CLI](https://github.com/google-gemini/gemini-cli/blob/main/docs/tools/mcp-server.md), [Qwen Code](https://github.com/QwenLM/qwen-code/blob/main/docs/users/features/mcp.md), [OpenCode](https://opencode.ai/docs/mcp-servers), [Cline CLI](https://docs.cline.bot/mcp/mcp-overview), [GitHub Copilot CLI](https://docs.github.com/en/copilot/how-tos/copilot-cli/customize-copilot/add-mcp-servers).

OpenCode 2 додає сервер лише до поточного проєкту. Для всіх проєктів поставте `--global` перед `--`.

## Програми з файлом JSON

Вставте це у файл своєї програми. Якщо у файлі вже є `mcpServers`, додайте лише рядок з `horoshop`.

```json
{
  "mcpServers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"] }
  }
}
```

| Програма | Де |
|---|---|
| [Cursor](https://cursor.com/docs/context/mcp) | `~/.cursor/mcp.json`, для одного проєкту `.cursor/mcp.json` |
| [VS Code з Copilot](https://code.visualstudio.com/docs/copilot/customization/mcp-servers) | `~/.copilot/mcp-config.json`. Додайте в рядок `"type": "stdio"` і `"tools": ["*"]`. Або виконайте «MCP: Add Server» і виберіть Copilot Global |
| [Windsurf, тепер Devin Desktop](https://docs.devin.ai/desktop/cascade/mcp) | `~/.config/devin/mcp_config.json`, у Windows `%APPDATA%\devin\mcp_config.json` |
| [Kiro](https://kiro.dev/docs/mcp/configuration/) | `~/.kiro/settings/mcp.json`, для одного проєкту `.kiro/settings/mcp.json` |
| [Warp](https://docs.warp.dev/agent-platform/capabilities/mcp/) | Settings, Agents, MCP servers, Add. Або `~/.warp/.mcp.json` |
| [Cline](https://docs.cline.bot/mcp/mcp-overview) | MCP Servers, Configure, Configure MCP Servers |
| [LM Studio](https://lmstudio.ai/docs/app/mcp) | Program, Install, Edit mcp.json |
| [JetBrains AI Assistant](https://www.jetbrains.com/help/ai-assistant/mcp.html) | Settings, Tools, AI Assistant, Model Context Protocol (MCP), Add |
| [Continue](https://docs.continue.dev/customize/deep-dives/mcp) | Новий файл `.continue/mcpServers/horoshop.json` у проєкті |
| [AnythingLLM](https://docs.anythingllm.com/mcp-compatibility/desktop) | `plugins/anythingllm_mcp_servers.json` у папці сховища програми, потім Refresh на сторінці Agent Skills |
| [Jan](https://docs.jan.ai/desktop/mcp) | Settings, MCP Servers, +. Замість JSON там поля: шлях іде в Command, `--tools compact` в Arguments |
| [Claude Desktop](https://modelcontextprotocol.io/docs/develop/connect-local-servers) вручну, для кількох магазинів | Settings, Developer, Edit Config. Той самий рядок, але без `args`. Закрийте Claude повністю і запустіть знову |

## Програми зі своїм форматом

[Zed](https://zed.dev/docs/ai/mcp), у `settings.json`:

```json
{
  "context_servers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"], "env": {} }
  }
}
```

[Kilo Code](https://kilo.ai/docs/automate/mcp/using-in-kilo-code), у `~/.config/kilo/kilo.jsonc`:

```json
{
  "mcp": {
    "horoshop": { "type": "local", "command": ["/full/path/horoshop-mcp", "--tools", "compact"], "enabled": true }
  }
}
```

[Amp](https://github.com/sourcegraph/amp-examples-and-guides/blob/main/guides/mcp/amp-mcp-setup-guide.md), у `~/.config/amp/settings.json` (Windows: `%APPDATA%\amp\settings.json`):

```json
{
  "amp.mcpServers": {
    "horoshop": { "command": "/full/path/horoshop-mcp", "args": ["--tools", "compact"] }
  }
}
```

[Goose](https://goose-docs.ai/docs/getting-started/using-extensions), у `~/.config/goose/config.yaml`:

```yaml
extensions:
  horoshop:
    name: horoshop
    type: stdio
    cmd: /full/path/horoshop-mcp
    args: [--tools, compact]
    enabled: true
    timeout: 300
```

[Hermes Agent](https://hermes-agent.nousresearch.com/docs/user-guide/features/mcp), у `~/.hermes/config.yaml`:

```yaml
mcp_servers:
  horoshop:
    command: /full/path/horoshop-mcp
    args: [--tools, compact]
```

[Crush](https://crush.charm.land/integrations/mcps), у `~/.config/crush/crushrc`:

```bash
mcp add horoshop --command /full/path/horoshop-mcp --env HOROSHOP_TOOLS compact
```

[Codex](https://developers.openai.com/codex/mcp) без його команди, у `~/.codex/config.toml`:

```toml
[mcp_servers.horoshop]
command = "/full/path/horoshop-mcp"
args = ["--tools", "compact"]
```

Вашої програми тут немає? Підійде будь-яка програма, що підтримує MCP через stdio. Їй потрібна лише команда: повний шлях до `horoshop-mcp`.

## Агенти зі своїми правами

Один `horoshop-mcp` обслуговує кількох агентів. Кожен агент має своє імʼя, свої права і свій рядок у налаштуваннях.

```bash
horoshop-mcp agent support full,orders:read
horoshop-mcp connect --agent support
```

Перша команда створює агента, який не змінює замовлень. Друга показує налаштування для нього, їх можна копіювати.

Рядок відрізняється від звичайного двома речами: назвою сервера і `--agent support`.

```bash
claude mcp add --scope user horoshop-support -- /full/path/horoshop-mcp --agent support
```

- `horoshop-mcp agents` відкриває сторінку з правами всіх агентів, інструмент за інструментом.
- `horoshop-mcp doctor --agent support` перевіряє, що бачить цей агент.
- Не лишайте в тій самій програмі звичайний рядок `horoshop`: через нього ШІ працюватиме без обмежень.
- Агент, якого ніхто не створив, не запускається.

[Як написати правило](../README.md#що-може-робити-ші).

## Якщо щось не працює

`horoshop-mcp doctor` перевіряє налаштування і доступ до кожного магазину.

| Що ви бачите | Що зробити |
|---|---|
| Програма не знаходить `horoshop-mcp` | Вкажіть повний шлях. Його покаже `horoshop-mcp connect` |
| `command not found` у терміналі після встановлення | Папки `~/.local/bin` немає у вашому `PATH`. Пишіть повний шлях або додайте папку |
| macOS каже, що не може перевірити розробника | Так буває з архівом, який завантажив браузер. Виконайте `xattr -d com.apple.quarantine /full/path/horoshop-mcp` |
| Windows SmartScreen зупиняє програму | Причина та сама. Візьміть команду для PowerShell або натисніть «Докладніше», «Усе одно запустити» |
| «Api module is not available» | Попросіть підтримку Хорошопу ввімкнути публічний API. Операції адмінки працюють і без нього |
| API не приймає логін, а адмінка приймає | API потрібен «Логін» адміністратора, а не e-mail |
| Програма каже, що інструментів забагато | Додайте `--tools compact` |
| ШІ каже `denied` | Правило цього не дозволяє. Відповідь називає це правило. `horoshop-mcp agents` показує і змінює правила. У Claude Desktop відкрийте сторінку розширення |

## Оновлення і видалення

Щоб оновити, виконайте команду встановлення ще раз. Для Claude Desktop відкрийте новий файл `.mcpb`.

Щоб видалити, приберіть програму і дві папки: `~/.config/horoshop-mcp` з магазинами й агентами та `~/.cache/horoshop-mcp` із сесіями. У Windows: `%APPDATA%\horoshop-mcp` і `%LOCALAPPDATA%\horoshop-mcp`.
