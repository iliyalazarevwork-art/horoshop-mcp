# Налаштування

- [Набір інструментів](#набір-інструментів)
- [Командний рядок](#командний-рядок)
- [Змінні й опції](#змінні-й-опції)
- [Файл з магазинами](#файл-з-магазинами)
- [Файл з агентами](#файл-з-агентами)

## Набір інструментів

ШІ читає список інструментів на початку кожного чату. Короткий список коштує менше.

| Налаштування | Що бачить ШІ |
|---|---|
| `--tools all` | Кожна операція окремим інструментом. Це варіант за замовчуванням. Підходить ШІ-програмам, які підвантажують інструменти за потреби |
| `--tools compact` | 3 інструменти: знайти операцію, виконати одну, виконати кілька. Через них доступні всі операції |
| `--tools orders,catalog` | Лише ці групи |
| `--tools compact,orders` | 3 інструменти, через які доступні лише замовлення |

`horoshop-mcp ops` показує всі операції. Назви груп є в [повному списку](operations.md).

## Командний рядок

Ті самі операції працюють і без ШІ. `ops` знаходить операцію за словами, `call` виконує її. Якщо термінал не знаходить `horoshop-mcp`, пишіть [повний шлях](install.md#повний-шлях).

```bash
horoshop-mcp ops редирект
horoshop-mcp call horoshop_orders_get '{"limit":5}'
horoshop-mcp call horoshop_admin_reports_dashboard '{"from":"2026-11-01","to":"2026-11-30"}'
```

У Windows PowerShell 5 перед кожною лапкою в JSON потрібен знак `\`: `'{\"limit\":5}'`.

Інші команди:

| Команда | Що робить |
|---|---|
| `horoshop-mcp login` | Додає магазин або змінює його логін, пароль і межу для ШІ |
| `horoshop-mcp connect` | Показує, що вписати в ШІ-програму |
| `horoshop-mcp doctor` | Перевіряє доступ до кожного магазину |
| `horoshop-mcp agents` | Відкриває сторінку з [правами агентів](security.md) |
| `horoshop-mcp help` | Показує всі команди й опції |

## Змінні й опції

Опція командного рядка має перевагу над змінною середовища.

| Змінна, опція | Що робить |
|---|---|
| `HOROSHOP_STORES_FILE`<br>`--stores` | JSON-файл з магазинами |
| `HOROSHOP_STORES` | Той самий JSON текстом |
| `HOROSHOP_DEFAULT_STORE`<br>`--store` | Магазин для викликів, у яких його не вказано |
| `HOROSHOP_TOOLS`<br>`--tools` | [Набір інструментів](#набір-інструментів) |
| `HOROSHOP_AGENT`<br>`--agent` | ШІ працює як цей [агент](security.md#дайте-права) |
| `HOROSHOP_AGENTS_FILE` | JSON-файл з агентами. За замовчуванням `~/.config/horoshop-mcp/agents.json` |
| `HOROSHOP_ACCESS`<br>`--access` | Межа для цієї ШІ-програми. За замовчуванням `full` |
| `HOROSHOP_READ_ONLY`<br>`--read-only` | `1`: те саме, що `--access read` |
| `HOROSHOP_BASE_URL`<br>`HOROSHOP_LOGIN`<br>`HOROSHOP_PASSWORD` | Один магазин без файлу |
| `HOROSHOP_TOKEN` | Готовий токен публічного API замість логіна |
| `HOROSHOP_MAX_RESPONSE_BYTES` | Найбільший розмір відповіді в байтах. За замовчуванням 40000 |
| `HOROSHOP_TIMEOUT_MS` | Скільки мілісекунд чекати на магазин. За замовчуванням 60000 |
| `HOROSHOP_PARALLEL` | Скільки запитів одночасно йде до одного магазину. За замовчуванням 8 |
| `HOROSHOP_WRITE_DEFAULT` | `apply`: зміна зберігається без `dryRun: false` |
| `HOROSHOP_CACHE_DIR` | Токени й сесії. За замовчуванням `~/.cache/horoshop-mcp` |

## Файл з магазинами

`~/.config/horoshop-mcp/stores.json`, у Windows `%APPDATA%\horoshop-mcp\stores.json`. Його створює команда `login`.

```json
{
  "myshop": { "baseUrl": "https://myshop.com.ua", "login": "api-user", "password": "…", "access": "read,content:write" }
}
```

Без `access` магазин має права `full`. Щоб додати ще один магазин, виконайте `horoshop-mcp login` ще раз.

## Файл з агентами

`~/.config/horoshop-mcp/agents.json`, у Windows `%APPDATA%\horoshop-mcp\agents.json`. Секретів у ньому немає.

```json
{
  "support": { "access": "full,orders:read", "stores": { "second-shop": "off" } },
  "content": "read,content:write"
}
```
