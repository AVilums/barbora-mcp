# barbora-mcp

A Rust [MCP](https://modelcontextprotocol.io/) server for [Barbora Latvia](https://barbora.lv).
Compare groceries by unit price, manage your cart and rebuild your usual basket
from past orders. One binary supports stdio, Streamable HTTP and a JSON API.

Unofficial and intended for personal use. Inspired by
[barbora-ee-mcp](https://github.com/cergfix/barbora-ee-mcp).
You review the cart and check out on Barbora.

## Try it with Codex

From the repository root with stable Rust and the Codex CLI installed, run

```sh
cargo install --locked --path .
codex mcp add barbora -- barbora-mcp
codex mcp list
```

Open a new Codex session and ask

> Search Barbora for “piens”. Compare three 2% milks by price per litre.
> Flag loyalty discounts and leave my cart unchanged.

Search works immediately. Use Latvian search terms and keep product IDs as
strings so they retain their leading zeroes.

## Tools

| Tool | What it does | Account |
| --- | --- | --- |
| `search_products` | Search by `q` or `query`, with optional `limit` up to 60 | No |
| `get_product` | Look up one 18-digit product `id` | No |
| `add_to_cart` | Set a final quantity by `id` or send up to 30 distinct `items` | Optional |
| `view_cart` | Show items, availability, fees and total | Yes |
| `remove_from_cart` | Remove a line by product `id` | Yes |
| `empty_cart` | Remove all lines | Yes |
| `list_orders` | List recent orders, default 5 and maximum 50 | Yes |
| `get_order` | Read purchases by `orderId` | Yes |
| `reorder_into_cart` | Restore quantities from one `orderId` | Yes |
| `add_repeating_items` | Add products bought in at least `minFrequency` (0.8) of the last `orderCount` (10) orders | Yes |

**Cart quantities are absolute.** Sending the example twice leaves two cartons.
Use the product’s order unit, minimum and step for weighted items.

```json
{"items":[{"id":"000000000000117516","quantity":2}]}
```

- With a session, writes go directly to Barbora. Check `verified`, `errors`,
  `unconfirmed` and `outOfStock` after a batch. Earlier changes can persist if a later item fails.
- Without a session, `add_to_cart` returns browser steps. A separate browser tool
  must run them in the same shopper tab and verify the cart. Until then the update is pending.
- Reorders use exact historical products and preserve unrelated lines. Recurring
  items use the most recent quantity. There are no automatic substitutions.
- Catalogue prices use the public shop. Check your account cart for availability,
  loyalty pricing and the final total.

## Connect your own account

Sign in on barbora.lv in your browser, including with Google. In Firefox,
open Developer Tools → Storage → Cookies → https://barbora.lv.
Use only your own `.BRBAUTH` value at the hidden prompt below. Treat it as a
password. Keep it out of chats, configuration files and shell history.

Run this in Bash to start a private local server. The separate access key lets
Codex connect without receiving your Barbora cookie.

```bash
export BARBORA_ACCESS_KEY="$(openssl rand -hex 32)"
read -rsp 'Barbora session value: ' session
echo
BARBORA_SESSION="$session" barbora-mcp serve &
server_pid=$!
unset session
codex mcp add barbora-private --url http://127.0.0.1:8080/mcp --bearer-token-env-var BARBORA_ACCESS_KEY
codex
```

> Use barbora-private to show my cart and last three orders. Don't change anything.

Then try “Set my cart to two cartons of the cheapest milk we compared.
Keep everything else and verify the quantity.” Refresh [your cart](https://barbora.lv/cart).

After exiting Codex, stop the server in the same shell.

```bash
kill "$server_pid"
unset BARBORA_ACCESS_KEY
codex mcp remove barbora-private
```

The server reads the session at startup. Repeat setup after expiry. Each
instance uses one account. Anyone with the access key can read its orders
and change its cart. Private HTTP mode requires a separate key of at least
32 ASCII characters and checks it on every route.

## HTTP and ChatGPT

Start without account credentials for a catalogue demo. Pick either command.

```sh
barbora-mcp serve

# Or build and run with Docker
docker build -t barbora-mcp .
docker run --rm -p 127.0.0.1:8080:8080 barbora-mcp
```

Test the JSON API from another terminal.

```sh
curl 'http://127.0.0.1:8080/api/products?q=piens&limit=3'
```

| Method | Path |
| --- | --- |
| GET | `/api/products?q=piens`, `/api/products/{id}` |
| GET, POST, DELETE | `/api/cart` |
| DELETE | `/api/cart/{id}` |
| POST | `/api/cart/repeating` |
| GET | `/api/orders?limit=5`, `/api/orders/{id}` |
| POST | `/api/orders/{id}/reorder` |

For **ChatGPT**, use the [custom MCP connection guide](https://help.openai.com/en/articles/12584461-connecting-custom-mcp-servers-in-chatgpt)
if your workspace allows it.

1. Run the server without a Barbora session. Set `BARBORA_PUBLIC_HOST` to your
   proxy hostname, e.g. `groceries.example.com`. The default `BARBORA_BIND` is
   `127.0.0.1:8080`.
2. Forward only `/mcp` through an HTTPS proxy with streaming enabled and rate
   limits, or use a Secure MCP Tunnel. Keep the JSON API local.
3. Connect `https://groceries.example.com/mcp` or select your tunnel.
   In a new chat, select the connection and try the milk comparison above.

The public demo has no authentication. Use local Codex for private shopping.
Shared accounts and per-user OAuth are outside this release.

## Development

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Tests run offline with fixtures and a loopback mock. Barbora's storefront
can change independently. Check read-only tools before testing real writes.

Version tags matching `v*` build Linux x64, Windows x64, macOS Intel and
Apple Silicon archives with SHA-256 checksums. [MIT license](LICENSE).
