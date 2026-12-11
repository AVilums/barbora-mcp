# barbora-mcp

A Rust [MCP](https://modelcontextprotocol.io/) server for [Barbora Latvia](https://barbora.lv).
Use Barbora with an agent. Compare, plan, create and save carts. 
One binary supports stdio, Streamable HTTP and a JSON API. Currently only stdio stable-ish.

Unofficial and intended for personal use.

You review the cart and check out on Barbora.

## Try it with Codex

From the repository root with stable Rust and the Codex CLI installed, run

```sh
cargo install --locked --path .
codex mcp add barbora -- barbora-mcp
codex mcp list
```

Open a new Codex session and ask

> Using Barbora, provide for us (2 people) a cart with 100 EUR budget for 7 day dinner + the actual meal recipes. Easy to make, tasty, no mushrooms, no seed oils, healthy. Save the cart as 'weekly-dinners-1.0'.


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

## Sign in with email and password

Use your Barbora email and **Barbora password**. If you registered with Google,
use the password reset link on [Barbora](https://barbora.lv/login) to set one.

```sh
barbora-mcp login
./scripts/barbora-codex resume
```

The password prompt hides input. Login checks your cart before saving the
credentials to the OS keyring. Linux desktops need a running Secret Service
such as GNOME Keyring. The launcher selects account mode for this Codex run.
For other stdio clients, use command `barbora-mcp` and argument `account`.


Each server signs in on its first account request and keeps session cookies
in memory. On HTTP 401 or 403 it signs in again and retries the request once.
Run `barbora-mcp login` to replace saved credentials or `barbora-mcp logout`
to delete them. Restart running clients after either change.

## Private HTTP and Docker

Supply `BARBORA_EMAIL` and `BARBORA_PASSWORD` through your deployment's
secret manager. These variables also work in default stdio mode. Private
HTTP requires a separate random `BARBORA_ACCESS_KEY` of at least 32 ASCII
characters. Every request needs `Authorization: Bearer <access key>`.
Each server shares one account across all authorized clients.

With those three variables exported and the image built, run

```sh
docker run --rm -p 127.0.0.1:8080:8080 \
  -e BARBORA_EMAIL -e BARBORA_PASSWORD -e BARBORA_ACCESS_KEY barbora-mcp
```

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
