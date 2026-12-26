# Операції

Цей файл робить програма: `horoshop-mcp ops --markdown > docs/operations.md`.

Перед зміною сервер показує план. Змінює він лише з `dryRun: false`. Кожна операція приймає ще `store` (назва магазину), `pick` (повернути лише ці поля) і `allowLarge` (без обмеження розміру відповіді).

Правило прав називає розділ групи (`orders:read`) або одну операцію (`admin_order_update:off`). Те, що працює з будь-яким записом (список, виклик API, зображення, вебхук), підкоряється розділу цього запису. Що дозволено кожній операції, показує `horoshop-mcp agents`.

Описи й параметри тут англійською: саме їх читає модель. Просити її можна українською.

- [Пошук і виконання](#пошук-і-виконання): 3
- [Магазини й доступ](#магазини-й-доступ): 2
- [Замовлення](#замовлення): 14
- [Каталог через публічний API](#каталог-через-публічний-api): 9
- [Покупці](#покупці): 5
- [Оплата, доставка, валюти](#оплата-доставка-валюти): 6
- [Вебхуки](#вебхуки): 2
- [Тестовий кошик на вітрині](#тестовий-кошик-на-вітрині): 6
- [Налаштування магазину](#налаштування-магазину): 12
- [SEO](#seo): 11
- [Дизайн](#дизайн): 12
- [Будь-який запис адмінки](#будь-який-запис-адмінки): 6
- [Товари в адмінці](#товари-в-адмінці): 8
- [Фіди маркетплейсів](#фіди-маркетплейсів): 6
- [Прямі запити](#прямі-запити): 2
- [Довідники](#довідники): 8
- [Шаблони товарів](#шаблони-товарів): 7
- [Мови](#мови): 4
- [Сторінки, категорії, блог, банери, фільтри](#сторінки-категорії-блог-банери-фільтри): 15

## Пошук і виконання

Група `meta`.

### horoshop_find

**Знайти інструмент.** Читає.

Finds operations of a Horoshop store by words in any language and gives their parameters. Then run them with horoshop_call or horoshop_batch.

- `query`: `string`. What to do, in a few words. Empty: the list of groups
- `group`: `string`. Only this group
- `limit`: `int`. Default 8

### horoshop_call

**Запустити будь-який інструмент.** Змінює багато записів одразу або назавжди.

Runs one operation. A write shows the plan first: repeat the call with dryRun:false to do it.

- `op` (обовʼязково): `string`. Name from horoshop_find
- `args`: `object`. Arguments of the operation
- `pick`: `[string]`. Return only these fields, e.g. ["orders.order_id"]
- `store`: `string`. Store, when there are several

### horoshop_batch

**Запустити кілька інструментів разом.** Змінює багато записів одразу або назавжди.

Runs several operations in one request. Reads run at the same time, writes run in order. After an error the next writes do not run.

- `calls` (обовʼязково): `[{id?: string, op: string, args?: object, each?: any, pick?: [string]}]`. Up to 50 operations
- `store`: `string`. Store for all operations
- `return`: `[string]`. Return only the results with these ids

## Магазини й доступ

Група `setup`.

### horoshop_list_stores

**Список магазинів.** Читає.

The configured stores: name, address and what this server may do there. Never shows logins.

### horoshop_check_auth

**Перевірити вхід у магазин.** Читає.

Checks the public API and the admin panel of a store. Without `store` it checks every store.

- `store`: `string`. Store name

## Замовлення

Група `orders`. Розділ прав: `orders`.

### horoshop_orders_get

**Замовлення.** Читає.

Orders, the newest first. `total_sum` is the money for the goods after discounts, without delivery. `user` is not a customer: group by phone. Empty `analytics` means an unknown source, not a direct visit. Comments and the edit history are in horoshop_admin_order_get.

- `from`: `string`. YYYY-MM-DD, time HH:MM:SS is optional
- `to`: `string`. YYYY-MM-DD, time HH:MM:SS is optional
- `ids`: `int|[int]`. Order numbers
- `status`: `int|[int]`. 1 new, 2 processing, 3 delivered, 4 cancelled, 6 shipped. All of them: horoshop_orders_get_statuses
- `additionalData`: `bool`. Adds the id of the post office
- `offset`: `int`
- `limit`: `int`. Default 20

### horoshop_orders_get_statuses

**Статуси замовлень.** Читає.

The order statuses of this store: id, title, and whether the status counts as a sale.

### horoshop_orders_update

**Змінити замовлення: статус, оплата, накладна.** Змінює багато записів одразу або назавжди.

Changes the status, the payment mark or the waybill of several orders. Status 4 (cancelled) is final: nobody can return the goods to stock later, so say returnStock with it.

- `orders` (обовʼязково): `[{order_id: int, status?: int, tracking_code?: string, payed?: 0|1}]`. What to change in each order
- `returnStock`: `bool`. Only with status 4, then required. true: the goods go back on stock

### horoshop_list_orders

**Замовлення, коротко.** Читає.

The same as horoshop_orders_get, with the filters in one object.

- `filters`: `{from?: string, to?: string, ids?: int|[int], status?: int|[int], additionalData?: bool, offset?: int, limit?: int}`. The same as in horoshop_orders_get

### horoshop_get_order

**Одне замовлення.** Читає.

One order by its number, as in horoshop_orders_get.

- `order_id` (обовʼязково): `int`. Order number

### horoshop_update_order_status

**Змінити статус замовлення.** Змінює багато записів одразу або назавжди.

Sets the status of one order. Status 4 (cancelled) is final and needs returnStock.

- `order_id` (обовʼязково): `int`. Order number
- `status_id` (обовʼязково): `int`. 1 new, 2 processing, 3 delivered, 4 cancelled, 6 shipped. All of them: horoshop_orders_get_statuses
- `returnStock`: `bool`. Only with status 4, then required. true: the goods go back on stock

### horoshop_admin_order_resolve

**Знайти замовлення за номером.** Читає.

The panel addresses an order by a record id that is not the order number. Give one of them, get both. A cancelled order has no readable number.

- `orderId`: `int`. Order number. Give this or adminId
- `adminId`: `id`. Record id of the panel. It is not the order number
- `maxProbes`: `int`. Cards that the search by number can open. Default 40
- `maxRows`: `int`. Not used: the search does not read the list

### horoshop_admin_order_get

**Картка замовлення з адмінки.** Читає.

Recipient, delivery, payment, comments of the buyer and the manager, lines, totals and status. A cancelled order cannot be opened.

- `orderId`: `int`. Order number. Give this or adminId
- `adminId`: `id`. Record id of the panel. It is not the order number
- `maxProbes`: `int`. Cards that the search by number can open. Default 40
- `maxRows`: `int`. Not used: the search does not read the list

### horoshop_admin_order_update

**Змінити картку замовлення.** Змінює.

Changes the recipient, the delivery address, the payment method, the paid mark and the comment of the manager. Lines cannot be changed. No digits in the name. A save makes the login of this server the manager of the order.

- `adminId` (обовʼязково): `id`. Record id of the panel, from horoshop_admin_order_resolve
- `name`: `string`. Recipient
- `phone`: `string`
- `email`: `string`
- `city`: `string`
- `cityId`: `id`. City id of the platform
- `address`: `string`. Only for a delivery with an address field
- `managerComment`: `string`
- `paymentType`: `id`. Payment method: its id or name from horoshop_payment_export
- `payed`: `bool`. The payment mark

### horoshop_admin_order_status_change

**Змінити статус або скасувати замовлення.** Змінює багато записів одразу або назавжди.

The only way to cancel and return the goods to stock. Status 4 is final: it needs returnStock and confirm:true.

- `orderId`: `int`. Order number. Give this or adminId
- `adminId`: `id`. Record id of the panel. It is not the order number
- `status` (обовʼязково): `int`. 1 new, 2 processing, 6 shipped, 3 delivered, 4 cancelled
- `returnStock`: `bool`. Only with status 4, then required. true: the goods go back on stock
- `confirm`: `bool`. true to do what cannot be taken back
- `verifyStock`: `bool`. Default true: count the stock before and after
- `stockCheckLimit`: `int`. Lines to count. Default 20, at most 100
- `maxProbes`: `int`. Cards that the search by number can open. Default 40
- `maxRows`: `int`. Not used: the search does not read the list

### horoshop_admin_order_delete

**Видалити замовлення.** Видаляє.

Deletes one order for good. A live order returns its goods to stock, a cancelled one does not. Needs confirm:true.

- `orderId`: `int`. Order number. Give this or adminId
- `adminId`: `id`. Record id of the panel. It is not the order number
- `verifyStock`: `bool`. Default true: count the stock before and after
- `stockCheckLimit`: `int`. Lines to count. Default 20, at most 100
- `maxProbes`: `int`. Cards that the search by number can open. Default 40
- `maxRows`: `int`. Not used: the search does not read the list
- `confirm`: `bool`. true to do what cannot be taken back

### horoshop_admin_order_print_url

**Адреса накладної для друку.** Читає.

The address of the panel that prints an existing Nova Poshta waybill. Open it in a browser with an admin login. It creates no waybill.

- `adminIds` (обовʼязково): `[id]`. Record ids of the panel, not order numbers
- `format` (обовʼязково): `marking|marking100x100|html`. marking and marking100x100: labels for the parcel. html: the waybill

### horoshop_admin_order_status_set

**Створити або змінити статус у довіднику.** Змінює.

The names and flags of the order statuses. Without id it creates a status. The list: horoshop_orders_get_statuses.

- `id`: `id`. Status id. Omit to create
- `titles`: `{ua|ru|en|pl|ro: string}`. Title by language. A new status needs ua
- `successful`: `bool`. Counts as a sale
- `inReports`: `bool`. Counts in reports
- `sortOrder`: `int`

### horoshop_admin_reports_dashboard

**Аналітика продажів.** Читає.

Orders, money, average check, conversion and top products for any period in one fast request: much faster than reading the orders. Without dates: this week and the week before. Steps without events are left out.

- `from`: `string`. YYYY-MM-DD
- `to`: `string`. YYYY-MM-DD. Default: today
- `compareFrom`: `string`. Start of a second period to compare with
- `compareTo`: `string`. Its end
- `by`: `hour|day|week|month`. Step of the rows: hour is for one day, month for several months. Default: by the length of the period
- `top`: `int`. Number of top products. Default 10

## Каталог через публічний API

Група `catalog`. Розділ прав: `products`.

### horoshop_catalog_export

**Товари.** Читає.

Products of the store. Ask only for the fields that you need. `presence` is the availability, `quantity` is not. `price` is the base price, `discount` is a percent. A characteristic is a text, or a text for each language.

- `expr`: `{parent?: string, parentId?: int|[int], article?: string|[string], displayInShowcase?: 0|1}`. Which products. Without it: all
- `offset`: `int`
- `limit`: `int`. Default 100 with includedParams, 20 without. Up to 20000
- `includedParams`: `[string]`. Only these fields, e.g. article, title, price, presence, images, characteristics, parent, link
- `excludedParams`: `[string]`. Drop these fields
- `lite`: `bool`. Default true: without description and marketplace_description

### horoshop_catalog_import

**Створити або змінити товари.** Змінює багато записів одразу або назавжди.

Creates products or changes the ones with the same `article`. A new product needs `title` and `parent`, and it is hidden until display_in_showcase:1 and presence. Characteristics are plain texts by the field names of the category template (horoshop_admin_template_schema). Icons go by title, not by id. `quantity` does not change the stock: horoshop_admin_product_stock_set does. New photos delete the old ones of the product: images.override:false keeps them.

- `products`: `[object]`. e.g. {article, title:{ua,ru}, price, price_old, discount, currency, presence, parent|{id}, description, short_description, seo_title, seo_description, characteristics:{…}, images:{links:[…],override:false}, icons:[…]}
- `productsFile`: `string`. Absolute path of a JSON file with a list of products, instead of `products`
- `verbose`: `bool`. Add the whole log of the store

### horoshop_catalog_process_images

**Привʼязати фото з FTP.** Змінює багато записів одразу або назавжди.

Attaches photos that lie on the FTP in /content/import_images/. Names: <article>@<n>.jpg, <article>@gallery_common@<n>.jpg, <article>@gallery_360@<n>.jpg.

- `removePrevImages`: `bool`. true deletes the old photos of these products, forever. Needs the access full

### horoshop_icons_export

**Стікери товарів.** Читає.

The stickers of products: id and title.

### horoshop_pages_export

**Категорії та сторінки.** Читає. Розділ прав: `content`.

The tree of categories and pages: id, parent, title.

- `parent`: `int`. Only the children of this page id

### horoshop_product_set_import

**Створити або змінити комплекти.** Змінює.

Creates sets «bought together» or changes the ones with the same `article`.

- `items` (обовʼязково): `[{article: string, title: any, products: [string], discountPercent?: number, initialPrice?: number, discountedPrice?: number, currency?: string, enabled?: bool, sortOrder?: int}]`. The sets

### horoshop_product_set_remove

**Видалити комплекти.** Видаляє.

Deletes sets by their articles. Never touches products.

- `articles` (обовʼязково): `[string]`. Articles of the sets

### horoshop_list_products

**Товари, коротко.** Читає.

The same as horoshop_catalog_export, with all parameters in one object.

- `filters`: `{expr?: {parent?: string, parentId?: int|[int], article?: string|[string], displayInShowcase?: 0|1}, offset?: int, limit?: int, includedParams?: [string], excludedParams?: [string], lite?: bool}`. The same as in horoshop_catalog_export

### horoshop_get_product

**Один товар.** Читає.

One product by its article, with every field.

- `product_id` (обовʼязково): `string`. Article

## Покупці

Група `customers`. Розділ прав: `customers`.

### horoshop_users_export

**Покупці.** Читає.

Registered customers, the newest first. Most buyers order without an account: they are only in the orders.

- `from`: `string`. Registration date YYYY-MM-DD
- `to`: `string`. Registration date YYYY-MM-DD
- `offset`: `int`
- `limit`: `int`. Default 50

### horoshop_users_import

**Створити або змінити покупців.** Змінює.

Creates customers or changes the ones with the same e-mail.

- `users` (обовʼязково): `[object]`. title and email are required. Also phone, country, city, address, note, newsletter_subscription 0|1, discount_card{discount,active,date_limit,status}; B2B: customer_group_id, balance, balance_currency, manager_id, site_link, company, role

### horoshop_customer_groups_export

**Групи покупців.** Читає.

Customer groups: price level, visible products, payment and delivery methods.

### horoshop_price_levels_export

**Типи цін.** Читає.

Price levels: retail, wholesale and others.

### horoshop_admin_coupons_generate

**Створити купони або сертифікати.** Змінює.

Makes discount codes in bulk. certificate: a sum of money for one use. coupon: a percent for several uses. The store invents the codes, the answer gives them. The list: horoshop_admin_list entity=coupons.

- `kind` (обовʼязково): `certificate|coupon`. certificate takes money off, coupon takes a percent off
- `amount` (обовʼязково): `number`. Certificate: money. Coupon: percent
- `count` (обовʼязково): `int`. How many codes, up to 500000
- `validUntil` (обовʼязково): `string`. Last day, YYYY-MM-DD
- `usesPerCoupon`: `int`. Only for coupon. Default 100

## Оплата, доставка, валюти

Група `checkout`. Розділ прав: `settings`.

### horoshop_payment_export

**Способи оплати магазину.** Читає.

The payment methods of the store. The ids are `payment_type.id` of the orders.

### horoshop_payment_methods

**Платіжні системи.** Читає.

The payment systems that Horoshop supports: LiqPay, WayForPay, monobank and others.

### horoshop_delivery_export

**Способи доставки магазину.** Читає.

The delivery methods of the store: price rules and allowed payment methods. The ids are `delivery_type.id` of the orders.

### horoshop_delivery_types

**Види доставки.** Читає.

The delivery types that Horoshop supports.

### horoshop_currency_export

**Валюти.** Читає.

Currencies and exchange rates.

- `iso`: `[string]`. Codes, e.g. UAH, USD
- `ids`: `[int]`. Currency ids
- `enabledOnly`: `bool`. Default true. When it is set, iso does not work

### horoshop_admin_checkout_option_set

**Увімкнути або вимкнути оплату чи доставку.** Змінює.

Shows or hides one way to pay or to deliver at the checkout, and changes its name. The ids: horoshop_payment_export and horoshop_delivery_export. A new one: horoshop_admin_record_save with the entity payment_methods or delivery_methods and the id addnew.

- `kind` (обовʼязково): `payment|delivery`. What the id is
- `id` (обовʼязково): `id`. From the export of the same kind
- `enabled`: `bool`. Buyers see it
- `titles`: `{ua|ru|en|pl|ro: string}`. Name by language

## Вебхуки

Група `webhooks`. Розділ прав: `settings`.

### horoshop_hooks_subscribe

**Надсилати події магазину на іншу адресу.** Змінює.

The store sends each event to your address. Up to 5 addresses for one event. Delivery takes about 5 minutes. Needs the plan Pro or higher.

- `event` (обовʼязково): `order_created|order_paid|order_update|user_signup|user_update|request_call_me|comments_created`. What the store tells about
- `target_url` (обовʼязково): `string`. Your https address

### horoshop_hooks_unsubscribe

**Прибрати вебхук.** Видаляє. Розділ прав: `settings`, `orders`, `customers`.

Removes one webhook. The list of webhooks: horoshop_admin_list with entity webhook_subscribers.

- `id` (обовʼязково): `int`. Id of the subscription
- `target_url` (обовʼязково): `string`. Its address

## Тестовий кошик на вітрині

Група `storefront`. Розділ прав: `orders`.

### horoshop_cart_get

**Тестовий кошик.** Читає.

The cart of the signed-in panel user, not of a buyer: lines with hashes, sum, discount and coupon. For checks of prices and promotions.

### horoshop_cart_add

**Додати товар у тестовий кошик.** Змінює.

Adds to the cart of the signed-in panel user at once. No order is made.

- `product` (обовʼязково): `id`. Article, or product id. Only digits: the id
- `quantity`: `int`. Default 1
- `type`: `string`. Default product

### horoshop_cart_set_quantity

**Кількість у тестовому кошику.** Змінює.

Sets the quantity of one line of the test cart at once.

- `hash` (обовʼязково): `string`. Hash of a line, from horoshop_cart_get
- `quantity` (обовʼязково): `int`. 1 or more

### horoshop_cart_remove

**Прибрати товар з тестового кошика.** Змінює.

Removes one line of the test cart at once.

- `hash` (обовʼязково): `string`. Hash of a line, from horoshop_cart_get

### horoshop_cart_apply_coupon

**Перевірити купон у тестовому кошику.** Змінює.

Applies a coupon code to the test cart at once and says whether it works and why not.

- `code` (обовʼязково): `string`. Coupon or gift card

### horoshop_checkout_inspect

**Що пропонує оформлення замовлення.** Читає.

Delivery and payment options and the form fields that a buyer sees for the test cart. An empty cart has no checkout.

## Налаштування магазину

Група `settings`. Розділ прав: `settings`.

### horoshop_admin_settings_get

**Налаштування магазину.** Читає.

The settings of the store by section, by name, or by a search in the settings page of the panel.

- `section`: `tracking|checkout|catalog|brand|social|info|prro`. Default: every section
- `keys`: `[string]`. Names, e.g. ["showCouponCode"]
- `fields`: `[string]`. Field names of the panel, e.g. ["extra[timezone]"]
- `search`: `string`. A word from the page, e.g. «Нова пошта»: gives fields with values
- `lang`: `ua|ru|en|pl|ro`. Language of the texts. Default: the main one
- `catalog`: `bool`. Only the list of names and fields
- `index`: `bool`. Every field of the page with its label, without values

### horoshop_admin_settings_checkout

**Змінити налаштування оформлення.** Змінює.

Changes the order form. Without parameters it shows the values.

- `showEmail`: `bool`. Show the e-mail field
- `requireEmail`: `bool`. The e-mail is required
- `requireAuthorization`: `bool`. A known e-mail must sign in
- `newsletterSubscription`: `bool`. Show the consent to a newsletter
- `newsletterSubscriptionDefault`: `bool`. The consent is on from the start
- `showCouponCode`: `bool`. Show the coupon field
- `showCountries`: `bool`. Show the country field
- `phoneMask`: `bool`. Phone mask for Ukraine
- `orderWithoutCallback`: `bool`. Show «Do not call me to confirm»
- `orderWithoutCallbackDefault`: `bool`. «Do not call» is on from the start
- `commentFieldExpanded`: `bool`. The comment field is open
- `quickOrderEnabled`: `bool`. Quick order
- `quickOrderShowName`: `bool`. Quick order: ask the name
- `quickOrderShowEmail`: `bool`. Quick order: ask the e-mail
- `quickOrderPriorityMobile`: `bool`. Quick order goes first on a phone

### horoshop_admin_settings_catalog

**Змінити налаштування каталогу.** Змінює.

Changes how the catalog and the product cards work. Without parameters it shows the values.

- `groupModifications`: `bool`. Group products by variants
- `useGeneratedTitle`: `bool`. Make titles for variants
- `compareItems`: `bool`. Comparison of products
- `allowListView`: `bool`. Products as a list
- `currencyRoundTo`: `int`. Digits after the point in prices
- `primarySort`: `string`. First sorting of the catalog
- `newIconDaysDuration`: `int`. Days with the sticker «New»
- `accessMultiplicity`: `bool`. Step of the quantity in the cart
- `accessUnitsOfMeasurement`: `bool`. Units of measurement
- `accessWholesalePrices`: `bool`. Wholesale prices by quantity
- `accessMinOrder`: `bool`. Minimal order
- `useResiduesByStock`: `bool`. Stock accounting
- `productsSetEnabled`: `bool`. Product sets
- `giftsEnabled`: `bool`. Gifts
- `specifyPrice`: `bool`. Button «Ask the price»
- `digitalProductsEnabled`: `bool`. Digital products
- `cartAddOpen`: `bool`. Open the cart after a product is added
- `checkAllParams`: `bool`. Similar products match in all characteristics
- `hintType`: `string`. Look of the hints for characteristics
- `mobileCardView`: `bool`. Big tiles on a phone
- `highlightUnavailableModifications`: `bool`. Mark variants that are out of stock
- `highlightMissingModifications`: `bool`. Mark variants that do not exist
- `contentCopyProtection`: `bool`. Protect texts from copying
- `omnibusPrice`: `bool`. Show the lowest price of 30 days (Omnibus)

### horoshop_admin_settings_brand

**Змінити назву й тексти магазину.** Змінює.

Changes the name, the slogan, the text about the store, the time zone. Without parameters it shows the values.

- `siteName`: `string`. Store name
- `headerSite`: `string`. Common part of page titles
- `siteDescription`: `string`. Description for social networks
- `slogan`: `string`. Slogan in the header
- `copyright`: `string`. Copyright in the footer
- `aboutStore`: `string`. «About the store» on the home page, HTML
- `timezone`: `string`. Time zone
- `multicurrencyEnabled`: `bool`. Several currencies
- `commentsModeration`: `bool`. Check reviews before they show
- `onlinePaymentModeration`: `bool`. Check online payments by hand
- `gmapApiKey`: `string`. Google Maps key
- `mapCode`: `string`. HTML code of the map
- `lang`: `ua|ru|en|pl|ro`. Language of the texts. Default: the main one

### horoshop_admin_store_info_set

**Змінити адресу, графік і вкладки товару.** Змінює.

Changes the address, the working hours and the tabs of the product page: delivery, payment, return, warranty.

- `siteName`: `string`. Store name
- `address`: `string`. Address
- `timetable`: `string`. Working hours, e.g. «Пн–Пт 10:00–19:00»
- `infoDelivery`: `string`. Product page, tab «Доставка», HTML
- `infoPayment`: `string`. Product page, tab «Оплата», HTML
- `infoReturn`: `string`. Product page, tab «Повернення», HTML
- `infoWarranty`: `string`. Product page, tab «Гарантія», HTML
- `infoConsult`: `string`. Product page, tab «Консультація», HTML
- `lang`: `ua|ru|en|pl|ro`. Language of the texts. Default: the main one

### horoshop_admin_settings_social_auth

**Змінити вхід через соцмережі.** Змінює.

Turns the sign-in buttons on or off. Without parameters it shows the values.

- `facebookAuth`: `bool`. Sign in with Facebook
- `googleAuth`: `bool`. Sign in with Google
- `linkedInAuth`: `bool`. Sign in with LinkedIn

### horoshop_admin_settings_tracking

**Змінити скрипти магазину.** Змінює.

Changes the code that stands on every page. A new value replaces the whole text. Without parameters it shows the values.

- `scriptOnTop`: `string`. Code after the tag <body> on every page
- `scriptOnBottom`: `string`. Code before </body>
- `scriptInHead`: `string`. Code inside <head>
- `ga4Id`: `string`. Id of the GA4 resource

### horoshop_admin_prro_get

**Налаштування ПРРО.** Читає.

The settings of Checkbox (ПРРО). Keys are hidden.

### horoshop_admin_prro_set

**Змінити налаштування ПРРО.** Змінює.

Changes the settings of Checkbox (ПРРО). Keys never come back in the answer.

- `enabled`: `bool`. Fiscal receipts on
- `automaticReceipts`: `bool`. Make receipts automatically
- `useTax`: `bool`. Send taxes
- `login`: `string`. Cashier login
- `password`: `string`. Cashier password
- `cashboxLicenseKey`: `string`. Licence key of the cash desk
- `sendCheckOnEmail`: `bool`. Send receipts by e-mail
- `sendCheckViaSms`: `bool`. Send receipts by SMS
- `footer`: `string`. Text at the end of a receipt
- `deliveryTitle`: `string`. Name of the delivery in a receipt
- `paymentTitle`: `string`. Name of the payment fee in a receipt
- `deliveryAsProduct`: `bool`. Delivery is a line of the receipt
- `deliveryArticle`: `string`. Article of the delivery
- `paymentAsProduct`: `bool`. The fee is a line of the receipt
- `paymentArticle`: `string`. Article of the fee
- `deliveryTaxCode`: `string`. Tax code of the delivery
- `paymentTaxCode`: `string`. Tax code of the fee

### horoshop_admin_store_contacts

**Змінити телефони й месенджери.** Змінює.

Reads the contacts of the header and of the contacts page. With contacts it replaces all rows of one language, so send the full list. Other languages stay.

- `contacts`: `[{type: phone|viber|telegram|whatsapp|email|skype|raw, value: string, display?: string, icon?: auto|ks|vodafone|life|phone}]`. The full new list. Omit to read
- `lang`: `ua|ru|en|pl|ro`. Default: the main one

### horoshop_admin_tracking_get

**Сервіси аналітики.** Читає.

Google Tag (GA4, Ads), GTM, Meta Pixel, TikTok, eSputnik, Binotel: on or off, the id, the place in the page. Finds services without an id and ids of a wrong form. Free code is in horoshop_admin_settings_tracking.

- `onlyEnabled`: `bool`. Default false

### horoshop_admin_tracking_set

**Налаштувати сервіс аналітики.** Змінює.

Turns a service on or off and sets its id. Warns when the id has a wrong form. Does not turn on a service that needs an id and has none.

- `service` (обовʼязково): `string`. Name or id: GA4, Google Ads, GTM head, GTM noscript, Facebook Pixel, TikTok, eSputnik, Binotel
- `enabled`: `bool`. The code is on the site
- `identifier`: `string`. G-…, GTM-…, AW-…, the number of the pixel. Empty text clears it
- `position`: `head|after_body|body_end|1|2|3`. Place of the code in the page
- `force`: `bool`. true: turn it on without an id

## SEO

Група `seo`. Розділ прав: `content`.

### horoshop_admin_seo_settings_get

**SEO-перемикачі.** Читає.

Pagination, canonical and breadcrumbs.

### horoshop_admin_seo_settings_set

**Змінити SEO-перемикачі.** Змінює.

Changes the pagination, the canonical and the breadcrumbs of the whole store.

- `paginationCanonicalFirstPage`: `bool`. Canonical of page 2, 3… leads to page 1
- `paginationNoindex`: `bool`. noindex on page 2, 3…
- `seoTextWithGetParams`: `bool`. Keep the SEO text on addresses with ?param=
- `catalogInBreadcrumbs`: `bool`. «Catalog» in the breadcrumbs
- `brandInBreadcrumbs`: `bool`. The brand in the breadcrumbs of a product

### horoshop_admin_robots_get

**Файл robots.txt.** Читає.

The robots.txt that search engines get. Horoshop makes it itself, nobody can edit it.

### horoshop_admin_sitemap_status

**Стан карти сайту.** Читає.

The parts of sitemap.xml: how many addresses each one has and when it was made.

### horoshop_admin_sitemap_regenerate

**Оновити карту сайту.** Змінює.

Asks Horoshop to build sitemap.xml now, for example after an import of products. Changes no data.

### horoshop_admin_redirect_list

**Список редиректів.** Читає.

The 301 redirects: id, old address, new address. `problems` names loops, doubles and redirects that hide a live page. Redirects that only add the last slash are counted, slashes:true lists them.

- `search`: `string`. A part of the old address, the new address or the title
- `slashes`: `bool`. Also /page → /page/
- `includeTargets`: `bool`. Also every address of the store with its handler and record
- `offset`: `int`
- `limit`: `int`. Default 100

### horoshop_admin_redirect_create

**Створити редирект.** Змінює.

An old address leads to a page of this store with a 301. The whole address counts: /old and /old/ are two redirects, a query too. Capital letters do not matter. Refuses an address that a live page or another redirect has.

- `uri` (обовʼязково): `string`. The old address
- `to`: `string`. Address of the page it leads to
- `handler`: `id`. Instead of `to`, with record: pages (also categories), products, blog, brands, filter_presets
- `record`: `id`. Id of the page, product…
- `force`: `bool`. true: write in spite of a conflict

### horoshop_admin_redirect_update

**Змінити редирект.** Змінює.

Changes the old address or the target of a redirect. A new target gives a new id.

- `id` (обовʼязково): `id`. From horoshop_admin_redirect_list
- `from`: `string`. New old address
- `to`: `string`. Address of the page it leads to
- `handler`: `id`. Instead of `to`, with record: pages (also categories), products, blog, brands, filter_presets
- `record`: `id`. Id of the page, product…
- `force`: `bool`. true: write in spite of a conflict

### horoshop_admin_redirect_bulk_create

**Створити багато редиректів.** Змінює.

Creates redirects from a list or a file, for example after a move from another platform. The dry run names every conflict. A conflict stops the whole call unless skipConflicts or force.

- `redirects`: `[{from: string, to?: string, handler?: id, record?: id}]`. The pairs
- `csvFile`: `string`. Absolute path: old,new in each line; comma, semicolon or tab
- `payloadFile`: `string`. Absolute path of JSON {"redirects":[…]}
- `skipConflicts`: `bool`. Create the clean ones, skip the rest
- `force`: `bool`. true: write in spite of a conflict

### horoshop_admin_redirect_generate_slashes

**Редиректи для останнього слеша.** Змінює.

The generator of the panel for whole sections: type 2 makes /page → /page/ (the usual one, without it /page gives 404), type 1 the other way. It can give existing redirects a new id. The answer shows the difference.

- `handlers` (обовʼязково): `[id]`. pages, products, blog, brands, filter_presets, files
- `type` (обовʼязково): `1|2`. 2: /page → /page/. 1: /page/ → /page
- `keepEmpty`: `bool`. Keep the rows with an empty address that it leaves

### horoshop_admin_redirect_delete

**Видалити редиректи.** Видаляє.

The old addresses give 404 after that.

- `id`: `id`. Redirect id
- `ids`: `[id]`. Several ids

## Дизайн

Група `design`. Розділ прав: `design`.

### horoshop_admin_design_get

**Налаштування дизайну.** Читає.

The settings of the theme: colours, fonts, buttons, blocks of the home page, header, footer. Without section it lists the sections. A value {source: db, field_name} lives in the store settings.

- `section`: `string`. common, header, footer, homepage, catalog, product, mobile… or deeper: common.style.button

### horoshop_admin_design_set

**Змінити дизайн.** Змінює.

Writes settings of the design. values: full paths from horoshop_admin_design_options. Or a patch for one section: groups are merged, values and lists are replaced. The store builds its styles itself. A change can be taken back with horoshop_admin_design_rollback.

- `values`: `object`. {"common.style.button.special.background":"#0a7"}
- `section`: `string`. Or a section: common.style
- `patch`: `object`. Only what changes in it: {"button":{"color":"#fff"}}
- `recompile`: `bool`. true: build the styles one more time after the save

### horoshop_admin_design_history

**Історія змін дизайну.** Читає.

The last changes of the design settings with their ids and dates. canTakeBack: horoshop_admin_design_rollback can return the values from before this change.

- `limit`: `int`. Default 20

### horoshop_admin_design_rollback

**Повернути дизайн, який був.** Змінює.

Takes one change of this server back, by its changeId: the settings and the banners that it touched. Later changes in other places stay. To do the change again, take the new changeId back.

- `id` (обовʼязково): `int`. Id of the change

### horoshop_admin_css_get

**Власний CSS магазину.** Читає.

The CSS that the owner added, for computers and for phones. available:false means that this store or this login has no CSS editor: the CSS is not known, not empty.

### horoshop_admin_css_set

**Змінити власний CSS.** Змінює.

Replaces the CSS for computers or for phones. The side that you do not give stays. Checks brackets and quotes first. Read it before: a value replaces the whole text.

- `desktop`: `string`. Full CSS for computers
- `mobile`: `string`. Full CSS for phones
- `force`: `bool`. true: write also when the current CSS reads empty or the check fails

### horoshop_admin_design_options

**Які налаштування дизайну є.** Читає.

Every setting that the design editor of the panel can change: its path, its name, the value now, the allowed values. Write it with horoshop_admin_design_set values={path: value}. Without search and section it counts the settings of each part.

- `search`: `string`. What to change: колір кнопки купити, шрифт, font
- `section`: `string`. Only this part: header, mobile.catalog, common.style
- `limit`: `int`. Default 30

### horoshop_admin_design_blocks

**Блоки сторінки.** Читає.

Which blocks stand on a page and in which order, on a computer and on a phone. on:false = hidden, unused = the design has it and the page does not show it. The settings of a block: horoshop_admin_design_options section=<settings>.<block>.

- `page`: `home|header|menu|footer|catalog|categories|product|brands|favorites`. Default home. menu is only on phones, footer only on computers
- `device`: `computer|phone`. Default both

### horoshop_admin_design_block_move

**Перемістити або сховати блок.** Змінює.

Puts one block of a page before or after another one, or in another part of the page, and turns it on or off. On computers and phones together, if device does not say more. horoshop_admin_design_rollback takes it back.

- `block` (обовʼязково): `string`. Block from horoshop_admin_design_blocks: brands
- `page`: `home|header|menu|footer|catalog|categories|product|brands|favorites`. Default home
- `before`: `string`. Block that comes after it
- `after`: `string`. Or the block over it
- `part`: `string`. Or a part of the page, to its end: bottom_right
- `on`: `bool`. false: buyers do not see it
- `device`: `computer|phone`. Default both

### horoshop_admin_banner_place_set

**Створити або змінити місце для банерів.** Змінює. Розділ прав: `design`, `content`.

A place on the home page where banners stand: how many in a row, the height, what is over it. Without section it makes a new place, then fill it with horoshop_admin_banner_create. A new form also changes the banners in it. horoshop_admin_design_rollback takes it back.

- `section`: `string`. Place from horoshop_admin_banners. Leave it out to make a new one
- `form`: `block|2x|3x|4x|blockplus|cover|wideblock|wide2x|wide3x|wide4x`. block: one picture, several change each other. 2x, 3x, 4x: so many side by side. blockplus: a big one and two small ones. cover, wide…: from edge to edge of the screen
- `size`: `s|m|l`. Height
- `gaps`: `0px|8px|16px|24px`. Between the pictures
- `radius`: `0px|2px|4px|8px`. Round corners
- `phoneLayout`: `default|slider|column|2-column`. A row on a phone. default: as on a computer
- `before`: `string`. Block of the home page that comes after it: brands. A new place goes to the top by default
- `after`: `string`. Or the block over it
- `showOn`: `any|computer|phone`
- `on`: `bool`. false: buyers do not see it
- `remove`: `bool`. true: the place goes away. Its banners stay in the panel, nobody sees them

### horoshop_admin_design_gallery

**Готові дизайни.** Читає.

Searches the ready designs that fit this store: number, name, demo shop, picture of the home page. Also says which design the store has. Without a filter it lists the categories, colours and styles. horoshop_admin_design_apply installs one.

- `search`: `string`. Number or a part of the name
- `category`: `string`. What the shop sells: Одяг і взуття
- `color`: `string`. Main colour: Чорний
- `style`: `string`. Мінімалізм, Темний…
- `limit`: `int`. Default 20

### horoshop_admin_design_apply

**Встановити готовий дизайн.** Змінює багато записів одразу або назавжди. Розділ прав: `design`, `content`.

Puts a design of the gallery on the store: colours, fonts, header, footer, blocks of the pages. Products, texts and the store's own CSS stay. Buyers see it at once. The banners of the store stay on in the places that the new design has. horoshop_admin_design_rollback with the changeId returns the old look and the banners.

- `design` (обовʼязково): `id`. Number or name from horoshop_admin_design_gallery
- `keepBanners`: `bool`. Default true. false: as in the panel, the banners go off and empty ones of the right size take their places

## Будь-який запис адмінки

Група `records`.

### horoshop_admin_login_check

**Перевірити вхід в адмінку.** Читає.

Checks that the admin panel accepts the login of this store.

### horoshop_admin_entities

**Види записів адмінки.** Читає.

Every kind of record in the admin panel, with its name for `entity`.

### horoshop_admin_list

**Будь-який список адмінки.** Читає.

A list of the admin panel: search, filters by column, any page. The store does the filtering, so a search in thousands of rows is fast.

- `entity` (обовʼязково): `id`. Name or number from horoshop_admin_entities, e.g. coupons, brands, pages, products
- `search`: `string`. A part of the text
- `searchColumn`: `string`. Column of the search: its title. Default: the first text column
- `filters`: `object`. Column title → value. A list for choices, «10..20» for numbers, «2026-12-01..2026-12-31» for dates
- `parent`: `id`. Only the records under this page
- `offset`: `int`
- `limit`: `int`. Default 50
- `page`: `int`. Page number from 1, instead of offset
- `perPage`: `int`. Rows on a page
- `maxRows`: `int`. The same as limit
- `langStatus`: `bool`. Also say which languages have a text. Up to 30 rows

### horoshop_admin_record_get

**Будь-який запис адмінки.** Читає.

The fields of one record: exact field names for horoshop_admin_record_save. Empty fields are only counted. Ask for a part of a big form with `fields`.

- `entity` (обовʼязково): `id`. Name or number from horoshop_admin_entities, e.g. coupons, brands, pages, products
- `id` (обовʼязково): `id`. Record id, or addnew for an empty form
- `parent`: `id`. Page id, for a new page or article
- `fields`: `[string]`. Only the fields whose name has one of these parts, e.g. seo_title
- `options`: `bool`. Add every choice of the select fields

### horoshop_admin_record_save

**Створити або змінити будь-який запис.** Змінює.

Sets any fields of any record. Shows «from → to» first. After the save it reads the record again and says what the store did not keep.

- `entity` (обовʼязково): `id`. Name or number from horoshop_admin_entities, e.g. coupons, brands, pages, products
- `id` (обовʼязково): `id`. Record id, or addnew to create
- `set`: `object`. Exact field name → new value, e.g. {"names[i18n][3][seo_title]":"…"}. 3 ua, 1 ru, 4 en, 5 pl, 6 ro
- `append`: `object`. Field name → text to add at the end
- `prepend`: `object`. Field name → text to add at the start
- `parent`: `id`. Page id, for a new page or article
- `allowNewFields`: `bool`. Send names that the form does not have
- `allowPlaceholderLoss`: `bool`. Allow a new text without the words {PRICE}, {title}
- `verbose`: `bool`. Full long texts in the answer

### horoshop_admin_record_delete

**Видалити будь-які записи.** Видаляє.

Deletes records forever. Check the plan: it shows what goes away.

- `entity` (обовʼязково): `id`. Name or number from horoshop_admin_entities, e.g. coupons, brands, pages, products
- `ids` (обовʼязково): `[id]`. Record ids
- `parent`: `id`. Page id, when the records are in a tree. Found by itself for pages and articles
- `withModifications`: `bool`. Products: delete their variants too

## Товари в адмінці

Група `products`. Розділ прав: `products`.

### horoshop_admin_product_stock_set

**Змінити залишки на складі.** Змінює.

Sets the warehouse stock of one product by a warehouse document. `quantity` is safe to repeat, `delta` moves it again each time. catalog_import cannot set stock.

- `article`: `string`. Exact article
- `productId`: `id`. Record id, instead of article
- `quantity`: `int`. New stock
- `delta`: `int`. Change: +5 or -2
- `warehouse`: `id`. Default: the one the panel selects

### horoshop_admin_products_price_set

**Змінити ціни багатьох товарів.** Змінює багато записів одразу або назавжди.

Prices by article: `items`, or `articles` with mode absolute|percent|amount. Over 50 products needs confirmProductCount, a change over 50 % needs confirmBigChange. Gives `rollback`.

- `articles`: `[string]`. Articles, exact
- `items`: `[{article: string, price?: number, priceOld?: number}]`. A price for each article
- `mode`: `absolute|percent|amount`. With articles. Default absolute
- `price`: `number`. Mode absolute
- `percent`: `number`. Mode percent: -10 is 10 % cheaper
- `amount`: `number`. Mode amount: -50 or 120
- `priceOld`: `number`. Old price for all. 0 clears it
- `setPriceOldFromCurrent`: `bool`. Old price := the price of now
- `roundTo`: `number`. Step for computed prices. Default 0.01
- `scaleThreshold`: `int`. Ask to confirm above fewer products than 50
- `changeThresholdPercent`: `number`. Ask to confirm above less than 50 %
- `confirmProductCount`: `int`. The exact number of products
- `confirmBigChange`: `bool`. true: the person agreed to a change over 50 %
- `allowMissing`: `bool`. Go on without the articles that do not exist

### horoshop_admin_products_group_edit

**Змінити багато товарів разом.** Змінює.

The group actions of the product list: show or hide, presence, sticker, countdown, marketplace, copy. `copy` creates products with the article copy_….

- `articles`: `[string]`. Articles, exact
- `productIds`: `[id]`. Record ids, instead of or with articles
- `operation` (обовʼязково): `display|presence|icons|countdown|marketplace|copy`. What to change. The other parameters name their operation
- `value`: `bool`. display: show. icons, marketplace: add or remove
- `presence`: `id`. Status title or id
- `icon`: `id`. Sticker title or id
- `marketplace`: `id`. Marketplace title or id
- `endTime`: `string`. countdown: «YYYY-MM-DD HH:MM» of the store, or ISO with a zone
- `utcOffsetMinutes`: `int`. Zone of the store for endTime. Default: Kyiv
- `message`: `object`. countdown: text by language, {"ua":"…"}
- `copyImages`: `bool`. copy: copy the photo files too
- `maxProducts`: `int`. Safety limit. Default 500

### horoshop_admin_products_merge

**Обʼєднати товари в один з варіантами.** Змінює багато записів одразу або назавжди.

The other products become variants of `main`. The panel has no way to split them again.

- `articles`: `[string]`. Articles, exact
- `productIds`: `[id]`. Record ids, instead of or with articles
- `main` (обовʼязково): `id`. Article or id of the product that stays

### horoshop_admin_export_characteristics

**Характеристики в Excel.** Читає.

Makes an .xlsx with the characteristics of one product template and gives its link. A new file each time.

- `templateId` (обовʼязково): `id`. From horoshop_admin_list entity data_templates

### horoshop_admin_price_import_parse

**Прочитати прайс постачальника.** Читає.

Reads a price file by address: its columns, sample rows, where each column would go, the settings and the suppliers. Changes nothing.

- `url` (обовʼязково): `string`. Address of the price file (xlsx, xls, csv, xml). The store downloads it, so it must be public
- `targetSearch`: `string`. Show the fields of a product with these letters
- `sampleRows`: `int`. Default 5

### horoshop_admin_price_import_run

**Імпортувати прайс постачальника.** Змінює багато записів одразу або назавжди.

Imports a price file into the catalog. Look first with price_import_parse. By default new products are created and existing ones updated.

- `url` (обовʼязково): `string`. Address of the price file (xlsx, xls, csv, xml). The store downloads it, so it must be public
- `columns`: `[any]`. One target for each column of the file: a field name or value from parse, null to skip. Default: by the headers
- `settings`: `object`. new, exist, missed, images: values from parse. «doNothing» means: create, update, leave. imageAppend keeps the old photos
- `supplierId`: `id`. Default: the first one
- `includeFirstRow`: `bool`. The first row is data, not headers
- `confirm`: `bool`. Needed for a file with more than 50 rows
- `confirmCatalogWide`: `bool`. Needed when `missed` changes products that are not in the file
- `maxSteps`: `int`. Default 60

### horoshop_admin_import_images

**Завантажити фото за артикулами.** Змінює багато записів одразу або назавжди.

Adds photos to products by file names: ART.jpg, ART@2.jpg, ART@gallery_common@1.jpg. With keepExistingGallery:false the old photos are removed.

- `files`: `[string]`. Absolute paths
- `dir`: `string`. Or a folder, not its subfolders
- `keepExistingGallery`: `bool`. Default true. false needs the access full

## Фіди маркетплейсів

Група `feeds`. Розділ прав: `products`.

### horoshop_admin_feed_list

**Фіди маркетплейсів.** Читає.

The feeds of the store: on or off, the public address of each, and whether an enabled one really answers with XML.

- `probe`: `bool`. Open the address of each enabled feed. Default true

### horoshop_admin_feed_set

**Увімкнути або вимкнути фід.** Змінює.

Switches one feed on or off, or changes the secret part of its address. A new alias breaks the link that the marketplace has.

- `feed` (обовʼязково): `id`. Feed id, system name (rozetka-feed) or exact title
- `enabled`: `bool`. The file is open by its address
- `alias`: `string`. 4 or more of A-Z a-z 0-9 . _ -
- `confirm`: `bool`. Needed to change an alias

### horoshop_admin_feed_generate

**Оновити файл фіду.** Змінює.

Builds the XML file of an enabled feed now. The data of the store does not change.

- `feed` (обовʼязково): `id`. Feed id, system name (rozetka-feed) or exact title

### horoshop_admin_feed_params_get

**Відповідність значень фіду.** Читає.

How presence and condition of products go into one feed, and the values it knows. The feed must be enabled for some feeds.

- `feed` (обовʼязково): `id`. Feed id, system name (rozetka-feed) or exact title

### horoshop_admin_feed_params_set

**Змінити відповідність значень фіду.** Змінює.

Maps a value of the store to a value of the feed, removes a mapping, or sets the two switches of the feed.

- `feed` (обовʼязково): `id`. Feed id, system name (rozetka-feed) or exact title
- `action` (обовʼязково): `map|unmap|flags`. map and unmap work with values, flags sets the switches
- `parameter`: `id`. map, unmap: id of the feed value, from params_get
- `localValueId`: `int`. Id of the value of the store
- `marketplaceValue`: `string`. Instead of parameter: the value of the feed
- `multipleLang`: `bool`. flags
- `useSharedPhotosGallery`: `bool`. flags

### horoshop_admin_feed_categories_get

**Категорії фіду.** Читає.

Categories of the store and their categories in an enabled feed.

- `feed` (обовʼязково): `id`. Feed id, system name (rozetka-feed) or exact title
- `full`: `bool`. The raw data of the panel, large

## Прямі запити

Група `api`.

### horoshop_auth

**Перевірити ключ API.** Читає.

Gets a token for the public API and keeps it. The answer never contains the token.

- `force_refresh`: `bool`. Log in again also when the token is alive

### horoshop_call_api

**Будь-яка функція API.** Змінює багато записів одразу або назавжди.

Calls any function of the public API by its name, for functions that have no operation here. Functions that change data show the plan first.

- `function_name` (обовʼязково): `string`. e.g. catalog/export
- `params`: `object`. Parameters without the token

## Довідники

Група `dictionaries`. Розділ прав: `products`.

### horoshop_admin_dictionaries

**Довідники.** Читає.

The dictionaries: lists of values behind select fields of products. `key` is what a template field uses.

### horoshop_admin_dictionary_create

**Створити довідник.** Змінює.

A new empty dictionary. Add values with horoshop_admin_dictionary_add_value and `book`.

- `title` (обовʼязково): `string`. Name

### horoshop_admin_dictionary_rename

**Перейменувати довідник.** Змінює.

Changes the name of a dictionary. Values keep their titles.

- `book`: `id`. Dictionary id
- `id`: `id`. The same as book
- `title` (обовʼязково): `string`. New name

### horoshop_admin_dictionary_delete

**Видалити довідник.** Видаляє.

Deletes a dictionary with all its values, forever. Needs confirm:true. Refused when products use a value.

- `book`: `id`. Dictionary id
- `id`: `id`. The same as book
- `confirm`: `bool`. Must be true to delete

### horoshop_admin_dictionary_values

**Значення довідника.** Читає.

Value ids and titles in the main language. deletable:false means products use the value.

- `book`: `id`. Dictionary id
- `id`: `id`. The same as book

### horoshop_admin_dictionary_value_set

**Змінити або перекласти значення.** Змінює.

Sets the title of a dictionary value per language. Other languages stay. dryRun shows the current titles.

- `book`: `id`. Dictionary id
- `id`: `id`. The same as book
- `valueId` (обовʼязково): `id`. Value id from horoshop_admin_dictionary_values
- `titles` (обовʼязково): `{ru|ua|en|pl|ro: string}`. New titles by language

### horoshop_admin_dictionary_add_value

**Додати значення в довідник.** Змінює.

With `book`: adds the value to the dictionary. Or with `characteristic` + `article`: writes it to this product, which creates the value; then it is in use.

- `value` (обовʼязково): `string`. Text of the value
- `book`: `id`. Dictionary id, to add without a product
- `characteristic`: `string`. Field name of the product, as in the catalog export
- `article`: `string`. Article of the product

### horoshop_admin_dictionary_value_delete

**Видалити значення довідника.** Видаляє.

Deletes one value forever. A value that products use stays: the store does not allow it.

- `book`: `id`. Dictionary id
- `id`: `id`. The same as book
- `valueId` (обовʼязково): `id`. Value id from horoshop_admin_dictionary_values

## Шаблони товарів

Група `templates`. Розділ прав: `products`.

### horoshop_admin_product_templates

**Шаблони товарів.** Читає.

Templates say which characteristics the products of a category have.

### horoshop_admin_product_template_get

**Один шаблон товару.** Читає.

The title and settings of a template. Its fields: horoshop_admin_template_schema.

- `id` (обовʼязково): `id`. Template id from horoshop_admin_product_templates

### horoshop_admin_product_template_set

**Змінити шаблон товару.** Змінює.

Sets fields of the template form, e.g. {"handler[title]":"…"}.

- `id` (обовʼязково): `id`. Template id from horoshop_admin_product_templates
- `set` (обовʼязково): `object`. Form field → value

### horoshop_admin_template_schema

**Поля шаблону.** Читає.

Groups and fields: param id, title, API name, type, dictionary. The catalog API drops a characteristic that is not here. ofVariant: the field belongs to a variant.

- `template` (обовʼязково): `id`. Template id from horoshop_admin_product_templates

### horoshop_admin_template_param_add

**Додати або змінити характеристику.** Змінює.

A new characteristic of a template; with paramId changes one and keeps the rest. A select needs `book`.

- `template` (обовʼязково): `id`. Template id from horoshop_admin_product_templates
- `group` (обовʼязково): `id`. Group id from horoshop_admin_template_schema
- `title` (обовʼязково): `string`. Label
- `name` (обовʼязково): `string`. API name: a-z, 0-9, _
- `type` (обовʼязково): `input|select|checkbox|number|textarea|htmlarea`. Field type
- `book`: `id`. Dictionary: 370 or book_370
- `multi`: `bool`. Several values, select only
- `inGrid`: `bool`. Column in the product list
- `paramId`: `id`. Field to change

### horoshop_admin_template_param_books

**Довідники для характеристики.** Читає.

The dictionaries a select field can use, as `book_<id>`.

- `template`: `id`. Template id from horoshop_admin_product_templates

### horoshop_admin_template_param_delete

**Видалити характеристику.** Видаляє.

Removes a characteristic. Products of this template lose its values forever.

- `template` (обовʼязково): `id`. Template id from horoshop_admin_product_templates
- `paramId` (обовʼязково): `id`. Field id from horoshop_admin_template_schema

## Мови

Група `languages`. Розділ прав: `settings`.

### horoshop_admin_languages

**Мови магазину.** Читає.

The languages with their ids, which are on the site, in the panel, and the main one.

### horoshop_admin_language_set

**Змінити мову.** Змінює.

Turns a language on or off and sets its name, currency and noindex. The main language stays on. This changes the whole storefront.

- `id` (обовʼязково): `id`. Language id or code
- `site_title`: `string`. Name on the site
- `enabled`: `0|1`. On the site
- `is_displayed_in_admin`: `0|1`. Fields in the panel
- `currency`: `string`. Currency id or code, e.g. PLN
- `noindex`: `0|1`. Hide from search engines

### horoshop_admin_interface_translation_get

**Знайти текст інтерфейсу.** Читає.

Theme texts of the storefront (buttons, labels, headings of characteristics). The key is the source text, often Russian. The value is what a buyer sees.

- `search` (обовʼязково): `string`. A part of the text
- `searchIn`: `key|value`. Default: both
- `lang`: `ua|ru|en|pl|ro`. Only this language
- `maxRows`: `int`. Default 100

### horoshop_admin_interface_translation_set

**Змінити текст інтерфейсу.** Змінює.

Sets one theme text, by `id` or by exact `key` with `lang`. Keep the words like {PRICE}.

- `id`: `id`. Row id from horoshop_admin_interface_translation_get
- `key`: `string`. Exact key, with lang
- `lang`: `ua|ru|en|pl|ro`. Language of the row
- `value` (обовʼязково): `string`. New text
- `allowPlaceholderLoss`: `bool`. Allow a text without the words {PRICE}

## Сторінки, категорії, блог, банери, фільтри

Група `content`. Розділ прав: `content`.

### horoshop_admin_page_get

**Сторінка або категорія.** Читає.

Address, template and texts by language of one page or category. id «addnew» gives the templates for a new one.

- `id` (обовʼязково): `id`. Id, path like «Каталог / Одяг», or addnew
- `parent`: `id`. Only with addnew

### horoshop_admin_page_seo_set

**Змінити SEO-тексти сторінки.** Змінює.

Title, H1, SEO fields and body of a page or category by language. append/prepend add to the stored text without sending it again.

- `id` (обовʼязково): `id`. Page or category id
- `parent`: `id`. Found by itself
- `langs`: `{ua|ru|en|pl|ro: {title|seo_title|seo_keywords|seo_description|h1|text: string}}`. New values
- `append`: `{ua|ru|en|pl|ro: {title|seo_title|seo_keywords|seo_description|h1|text: string}}`. Added after the stored value
- `prepend`: `{ua|ru|en|pl|ro: {title|seo_title|seo_keywords|seo_description|h1|text: string}}`. Added before it
- `verbose`: `bool`. Also the full stored texts after the save
- `allowPlaceholderLoss`: `bool`. true: a new text can lose words like {title}
- `payloadFile`: `string`. Absolute path of a JSON file with long arguments of this call

### horoshop_admin_page_create

**Створити текстову сторінку.** Змінює.

Creates an info page with a working address and body, and checks that it opens. Top level texts are Ukrainian, `ru` is Russian.

- `parent`: `id`. Id or path. Default: the home page
- `title` (обовʼязково): `string`
- `slug`: `string`. Default: from the title
- `seoTitle`: `string`
- `seoKeywords`: `string`
- `seoDescription`: `string`
- `h1`: `string`
- `text`: `string`. Body HTML
- `ru`: `{title|seoTitle|seoKeywords|seoDescription|h1|text: string}`. The same texts in Russian
- `inMenu`: `bool`. In the menu of the site
- `template`: `id`. Template id or label. Default: text page

### horoshop_admin_category_create

**Створити категорію.** Змінює.

Creates a category with SEO texts, address, cover and flags, and checks that it opens. Top level texts are Ukrainian, `ru` is Russian.

- `parent` (обовʼязково): `id`. Id or path of the parent
- `title` (обовʼязково): `string`
- `slug`: `string`. Default: from the title
- `seoTitle`: `string`
- `seoKeywords`: `string`
- `seoDescription`: `string`
- `h1`: `string`
- `seoText`: `string`. HTML
- `ru`: `{title|seoTitle|seoKeywords|seoDescription|h1|seoText: string}`. The same texts in Russian
- `discount`: `string`. Percent
- `inPopularMenu`: `bool`. A popular category
- `showNav`: `bool`. Links to the subcategories
- `showPagesOnly`: `bool`. Subcategories only
- `listView`: `string`. 1: products as a list, 0: as tiles
- `inMenu`: `bool`. In the menu of the site
- `template`: `id`. Template id or label. Default: the catalog product template
- `cover`: `{path|url|base64|filename|contentType: string}`. Picture

### horoshop_admin_category_update

**Змінити категорію.** Змінює.

Changes only the given fields of a category: texts, address (the store adds the redirect), flags, cover.

- `id` (обовʼязково): `id`. Category id
- `parent`: `id`. Found by itself
- `title`: `string`
- `slug`: `string`. New address
- `seoTitle`: `string`
- `seoKeywords`: `string`
- `seoDescription`: `string`
- `h1`: `string`
- `seoText`: `string`. HTML
- `ru`: `{title|seoTitle|seoKeywords|seoDescription|h1|seoText: string}`. The same texts in Russian
- `discount`: `string`. Percent
- `inPopularMenu`: `bool`. A popular category
- `showNav`: `bool`. Links to the subcategories
- `showPagesOnly`: `bool`. Subcategories only
- `listView`: `string`. 1: products as a list, 0: as tiles
- `inMenu`: `bool`. In the menu of the site
- `cover`: `{path|url|base64|filename|contentType: string}`. New picture
- `append`: `{seoText?: string, ru?: {seoText?: string}}`. Added after the stored SEO text
- `prepend`: `{seoText?: string, ru?: {seoText?: string}}`. Added before it
- `verbose`: `bool`. Also the full stored texts after the save
- `allowPlaceholderLoss`: `bool`. true: a new text can lose words like {title}
- `payloadFile`: `string`. Absolute path of a JSON file with long arguments of this call

### horoshop_admin_blog_post_create

**Написати статтю в блог.** Змінює.

Creates an article with texts, date and cover, and checks that it opens. Top level texts are Ukrainian, `ru` is Russian. Published unless active:false.

- `title` (обовʼязково): `string`
- `announce`: `string`. Short text of the list
- `text`: `string`. Body HTML
- `h1`: `string`
- `seoTitle`: `string`
- `seoKeywords`: `string`
- `seoDescription`: `string`
- `ru`: `{title|announce|text|h1|seoTitle|seoKeywords|seoDescription: string}`. The same texts in Russian
- `slug`: `string`. Default: from the title
- `date`: `string`. YYYY-MM-DD
- `active`: `bool`. Default true
- `promo`: `bool`. Marks the article as a sale, «Акція»
- `disallowComments`: `bool`. Readers cannot comment
- `cover`: `{path|url|base64|filename|contentType: string}`. Cover, about 1200x400. Not WEBP
- `image`: `{path|url|base64|filename|contentType: string}`. Preview, about 1200x800
- `rubric`: `id`. Id or path of the section. Default: the blog
- `parent`: `id`. Same as rubric
- `payloadFile`: `string`. Absolute path of a JSON file with long arguments of this call

### horoshop_admin_blog_post_update

**Змінити статтю блогу.** Змінює.

Changes only the given fields. append/prepend add to the stored body or announce. The article stays in its section unless rubric is given.

- `id` (обовʼязково): `id`. Article id
- `title`: `string`
- `announce`: `string`
- `text`: `string`
- `h1`: `string`
- `seoTitle`: `string`
- `seoKeywords`: `string`
- `seoDescription`: `string`
- `ru`: `{title|announce|text|h1|seoTitle|seoKeywords|seoDescription: string}`. The same texts in Russian
- `slug`: `string`
- `date`: `string`. YYYY-MM-DD
- `active`: `bool`
- `promo`: `bool`. Marks the article as a sale, «Акція»
- `disallowComments`: `bool`. Readers cannot comment
- `cover`: `{path|url|base64|filename|contentType: string}`. Not WEBP
- `image`: `{path|url|base64|filename|contentType: string}`
- `rubric`: `id`. Moves the article
- `parent`: `id`. Same as rubric
- `append`: `{text?: string, announce?: string, ru?: {text?: string, announce?: string}}`. Added after the stored text
- `prepend`: `{text?: string, announce?: string, ru?: {text?: string, announce?: string}}`. Added before it
- `verbose`: `bool`. Also the full stored texts after the save
- `allowPlaceholderLoss`: `bool`. true: a new text can lose words like {title}
- `payloadFile`: `string`. Absolute path of a JSON file with long arguments of this call

### horoshop_admin_banners

**Банери та місця для них.** Читає.

The places for banners of this design in the order of the page, the picture size of each place, and the banners in it: pages, picture, link, texts. notVisible says why buyers do not see a banner. Delete one with horoshop_admin_record_delete entity=banners.

- `section`: `string`. Only this place

### horoshop_admin_banner_create

**Додати банер.** Змінює.

Puts a picture, or only a colour with texts and buttons, in a place of the design. section top is a line of text over the header. Refuses a place that no page shows. Without a picture file: background and elements.

- `section` (обовʼязково): `string`. Place from horoshop_admin_banners: banner_line_1, top, banner_line_top…
- `title` (обовʼязково): `string`. Name in the panel
- `template`: `string`. Not needed: the place decides the form
- `path`: `string`. Absolute path of the picture
- `url`: `string`. Or an https address of it
- `base64`: `string`. Or its bytes
- `filename`: `string`
- `contentType`: `string`
- `page`: `id|[id]`. Pages that show it: ids or paths. A new banner: default 1, the home page
- `link`: `string`. Where a click goes: /sale/, https://… or a page id
- `alt`: `string`. Text of the picture for search engines
- `imageTitle`: `string`. Hint over the picture
- `borderColor`: `string`. #rrggbb
- `background`: `string`. #rrggbb. Behind the picture or instead of it
- `elements`: `[{id?: string, type?: text|button|image, text?: string, image?: string, x?: number, y?: number, width?: number, size?: number, color?: string, background?: string, radius?: number, bold?: bool, align?: left|center|right, link?: string, newTab?: bool}]`. Texts and buttons over the picture: the whole new list, up to 12
- `text`: `string`. Only section top: the line over the header
- `textColor`: `string`. Only top
- `height`: `s|m|l`. Only top
- `device`: `any|desktop|mobile`. Only top: who sees it
- `closeButton`: `bool`. Only top: a buyer can close it
- `lang`: `id`. ua, ru, en… Default: every language of the store
- `enabled`: `bool`. false: buyers do not see it
- `position`: `int`. 1 = the first in its place. A new banner: default the last
- `allowInvisibleSection`: `bool`. true: also when no page shows it

### horoshop_admin_banner_update

**Змінити банер.** Змінює.

Changes only what you name: the picture, the link, the texts over it, the pages, the place, the order (position). enabled:false hides it.

- `id` (обовʼязково): `int`. Banner id
- `section`: `string`. Move it to another place
- `title`: `string`. Name in the panel
- `path`: `string`. Absolute path of the picture
- `url`: `string`. Or an https address of it
- `base64`: `string`. Or its bytes
- `filename`: `string`
- `contentType`: `string`
- `page`: `id|[id]`. Pages that show it: ids or paths. A new banner: default 1, the home page
- `link`: `string`. Where a click goes: /sale/, https://… or a page id
- `alt`: `string`. Text of the picture for search engines
- `imageTitle`: `string`. Hint over the picture
- `borderColor`: `string`. #rrggbb
- `background`: `string`. #rrggbb. Behind the picture or instead of it
- `elements`: `[{id?: string, type?: text|button|image, text?: string, image?: string, x?: number, y?: number, width?: number, size?: number, color?: string, background?: string, radius?: number, bold?: bool, align?: left|center|right, link?: string, newTab?: bool}]`. Texts and buttons over the picture: the whole new list, up to 12
- `text`: `string`. Only section top: the line over the header
- `textColor`: `string`. Only top
- `height`: `s|m|l`. Only top
- `device`: `any|desktop|mobile`. Only top: who sees it
- `closeButton`: `bool`. Only top: a buyer can close it
- `lang`: `id`. ua, ru, en… Default: every language of the store
- `enabled`: `bool`. false: buyers do not see it
- `position`: `int`. 1 = the first in its place. A new banner: default the last
- `allowInvisibleSection`: `bool`. true: also when no page shows it

### horoshop_admin_indexed_filter_create

**Додати індексований фільтр.** Змінює.

Lets search engines index the pages of the chosen filters in one category.

- `title` (обовʼязково): `string`
- `page` (обовʼязково): `id`. Category id or path
- `filters` (обовʼязково): `[id]`. Filter ids or names. A wrong one gives the list
- `enabled`: `bool`. Default true

### horoshop_admin_indexed_filter_update

**Змінити індексований фільтр.** Змінює.

Changes title, category, filters or the switch of an indexed filter.

- `id` (обовʼязково): `id`. Record id
- `title`: `string`
- `page`: `id`. Category id or path
- `filters`: `[id]`. The full new list: names or ids of filters
- `enabled`: `bool`

### horoshop_admin_filter_preset_create

**Створити сторінку фільтра.** Змінює.

A page of a category with one filter on, with own address, title and SEO texts. params like «color=8»: the number of the filter value, not the product color id.

- `page` (обовʼязково): `id`. Category id or path
- `params` (обовʼязково): `string`. The filter as in the address, e.g. color=8
- `slug` (обовʼязково): `string`. Address of the new page
- `title` (обовʼязково): `{ua?: string, ru?: string}`. ua is required
- `seo`: `{ua?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}, ru?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}}`
- `enabled`: `bool`
- `sortorder`: `int`
- `aliasParent`: `id`. Id of the address node, when the automatic one is wrong

### horoshop_admin_filter_preset_update

**Змінити сторінку фільтра.** Змінює.

Changes only the given fields of a filter preset. append/prepend add to the stored SEO texts.

- `id` (обовʼязково): `id`. Preset id
- `page`: `id`. Category id or path
- `params`: `string`. The filter as in the address, e.g. color=8
- `slug`: `string`. New address
- `title`: `{ua?: string, ru?: string}`
- `seo`: `{ua?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}, ru?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}}`
- `append`: `{ua?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}, ru?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}}`. Added after the stored text
- `prepend`: `{ua?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}, ru?: {seoTitle|seoKeywords|seoDescription|seoText|h1: string}}`. Added before it
- `verbose`: `bool`. Also the full stored texts after the save
- `allowPlaceholderLoss`: `bool`. true: a new text can lose words like {title}
- `enabled`: `bool`
- `sortorder`: `int`
- `aliasParent`: `id`. Id of the address node, when the automatic one is wrong

### horoshop_admin_upload_image

**Завантажити зображення куди завгодно.** Змінює.

Without target/field: puts a picture in the file library and gives its url for page texts. With target, or entity+id+field: fills that file field of a record or of the settings. remove:true clears it (library: needs filename). A replaced file is saved on disk first.

- `target`: `header_logo|footer_logo|print_logo|mobile_logo|og_image|favicon|watermark|category_cover|brand_logo|benefit_image|color_icon|filter_color_icon|payment_icon|admin_avatar|customer_avatar|service_file`. A named field. category_cover and record fields need id
- `entity`: `id`. With `field`: the kind of record
- `field`: `string`. With `entity` and `id`: the exact name of a file input
- `id`: `id`. Record or category id
- `path`: `string`. Absolute path of a local file
- `url`: `string`. An https address or a data: URI
- `base64`: `string`. The bytes
- `filename`: `string`. Default: from the path or the address
- `contentType`: `string`. Default: from the bytes
- `remove`: `bool`. Delete instead of upload. Needs the access full
