# barbora-mcp

Plan meals, compare unit prices and save baskets on [Barbora Latvia](https://barbora.lv).
This unofficial Rust server supports local MCP over stdio, Streamable HTTP and
a JSON API. You review the basket and check out on Barbora.

## Local setup

Install the binary and create a private `.env` file.

```sh
cargo install --locked --path .
cp .env.example .env
```

Edit `.env` with your Barbora email and password. If you registered with
Google, set a Barbora password through [password recovery](https://barbora.lv/login).
Keep `.env` on your own machine. It is ignored by git. Check the connection with
`barbora-mcp status` from the repository directory. This reads the cart without
changing it.

To use plain Codex from any directory, add this to `~/.codex/config.toml`.
Replace `/absolute/path/to` with the actual location of this repository.

```toml
[mcp_servers.barbora]
command = "barbora-mcp"
args = ["--env-file", "/absolute/path/to/barbora-mcp/.env"]
```

Restart Codex, then try “Show my Barbora cart.” If no credentials are
configured, the MCP gives setup instructions and still supports catalogue
search. Use `barbora-mcp --env-file /path/to/.env status` to check a file
from any directory. Environment variables take precedence over file values.

> Plan seven easy dinners for two under €100. Include recipes, skip mushrooms
> and seed oils, and save the basket as “weekly-dinners-1.0”.

## Tools

| Tool | What it does | Account |
| --- | --- | --- |
| `search_products` | Search by `q` or `query`, with optional `limit` up to 60 | No |
| `get_product` | Look up one 18-digit product `id` | No |
| `add_to_cart` | Set a final quantity by `id` or send up to 30 distinct `items` | Yes |
| `save_cart` | Save the current basket under a new `name` | Yes |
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

- Cart updates require sign-in. Check `verified`, `errors`,
  `unconfirmed` and `outOfStock` after a batch. Earlier changes can persist if a later item fails.
- Reorders use exact historical products and preserve unrelated lines. Recurring
  items use the most recent quantity. There are no automatic substitutions.
- Catalogue prices use the public shop. Check your account cart for availability,
  loyalty pricing and the final total.

## Docker Compose

Use the same `.env` file. Add a random `BARBORA_ACCESS_KEY`, then start the
service.

```sh
openssl rand -hex 32  # copy the result into BARBORA_ACCESS_KEY in .env
docker compose up --build -d
```

The MCP endpoint is `http://127.0.0.1:8080/mcp`. Requests must include
`Authorization: Bearer <BARBORA_ACCESS_KEY>`. The JSON API uses the same key.
The server signs in on the first account request, keeps the Barbora session
in memory and renews it after expiry. One instance serves one account.

```sh
docker compose logs -f
docker compose down
```

## HTTP and ChatGPT

For a local HTTP server without Docker, run `barbora-mcp serve` from this
repository. It loads `.env` automatically. To use public catalogue search only,
run it without a `.env` file or account environment variables.

Test the JSON API from another terminal.

```sh
curl 'http://127.0.0.1:8080/api/products?q=piens&limit=3'
```

| Method | Path |
| --- | --- |
| GET | `/api/products?q=piens`, `/api/products/{id}` |
| GET, POST, DELETE | `/api/cart` |
| DELETE | `/api/cart/{id}` |
| POST | `/api/cart/save`, `/api/cart/repeating` |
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
   In a new chat, select the connection and ask for the cheapest milk per litre.

The public demo has no authentication. Use local Codex for private shopping.
Shared accounts and per-user OAuth are outside this release.

## Development

- `src/barbora/` handles catalogue, cart, order and session requests.
- `src/transport/` exposes those operations over MCP and HTTP.
- `src/config.rs` reads environment settings and validates server startup.
- `tests/` holds tests and fixtures.


```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Tests run offline with fixtures and a loopback mock. Barbora's storefront
can change independently. Check read-only tools before testing real writes.

Version tags matching `v*` build Linux x64, Windows x64, macOS Intel and
Apple Silicon archives with SHA-256 checksums. [MIT license](LICENSE).
