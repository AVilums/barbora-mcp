# barbora-mcp

[![M8ven Score](https://m8ven.ai/badge/mcp/avilums-barbora-mcp-ncp3uv?v=2895417a277024dd5459ddccb31d62c7)](https://m8ven.ai/mcp/avilums-barbora-mcp-ncp3uv?s=readme)

Plan meals, compare unit prices and save baskets on Barbora in [Latvia](https://barbora.lv), [Estonia](https://barbora.ee) and [Lithuania](https://barbora.lt).
Unofficial, for personal use. Rust server runs MCP over local stdio or Streamable HTTP.
You review the basket and check out on Barbora.

Inspired by: [barbora-ee-mcp](https://github.com/cergfix/barbora-ee-mcp). 
Started work on this before I found it, then I figured it is capable of overriding region. 
This version starts faster, uses less memory and skips the browser. See the [benchmarks](#benchmarks).

## Local setup

Install the binary and create a private `.env` file.

```sh
cargo install --locked --path .
cp .env.example .env
```

Set `BARBORA_REGION` in `.env` to `lv` (default), `ee` or `lt`. Each server uses one store. Add your email and password for that region store there as well.

If you registered with Google, use password recovery on that store’s login page.
Check the connection with `barbora-mcp status` from the repository directory. It reads the cart without changing it.

To use plain Codex (similar to other CLIs) from any directory, add this to `~/.codex/config.toml`.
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
| `search_products` | Search by `q` (also accepts `query`), with optional `limit` up to 60 | No |
| `get_product` | Look up one 18-digit product `id` | No |
| `add_to_cart` | Set a final quantity by `id` or send up to 30 distinct `items` | Yes |
| `save_cart` | Save the current basket under a new `name` | Yes |
| `view_cart` | Show items, availability, fees and total | Yes |
| `remove_from_cart` | Remove a line by product `id` | Yes |
| `empty_cart` | Remove all lines | Yes |
| `list_orders` | List recent orders, default 5 and maximum 50 | Yes |
| `get_order` | Read purchases by `orderId` | Yes |

**Cart quantities are absolute.** Sending the example twice leaves two cartons.
Use the product’s order unit, minimum and step for weighted items.

```json
{"items":[{"id":"000000000000117516","quantity":2}]}
```

- Cart updates require sign-in. Check `verified`, `errors`,
  `unconfirmed` and `outOfStock` after a batch. Earlier changes can persist if a later item fails.
  If Barbora adjusts a quantity, `verified` is false and the error includes
  `requestedQuantity` and `actualQuantity` in the product’s order unit.
- Replies are compact JSON: empty fields are left out, `status` appears only
  for unavailable products, and search results omit links (`get_product` has them).
- With credentials configured, search and product lookups use your cart’s store.
  Without credentials, they use the public store. Check the cart for final prices.

## Docker Compose

Use the same `.env` file. Add a random `BARBORA_ACCESS_KEY`, then start the
service.

```sh
openssl rand -hex 32  # copy the result into BARBORA_ACCESS_KEY in .env
docker compose up --build -d
```

The MCP endpoint is `http://127.0.0.1:8080/mcp`. Requests must include
`Authorization: Bearer <BARBORA_ACCESS_KEY>`.
The server signs in on the first account request, keeps the Barbora session
in memory and renews it after expiry. One instance serves one account.

```sh
docker compose logs -f
docker compose down
```

To connect from a remote client, deploy behind HTTPS and route the same
`/mcp` endpoint to the container. Use a client that supports Streamable HTTP
and bearer authentication. Set `BARBORA_PUBLIC_HOST` to the proxy hostname.

## Benchmarks

My “trust me bro” benchmarks. One machine, three grocery servers.

| | barbora-mcp | [barbora-ee-mcp](https://github.com/cergfix/barbora-ee-mcp/tree/7003527) | [selver-mcp](https://github.com/martparve/selver-mcp/tree/18dc729) |
| --- | ---: | ---: | ---: |
| Launch to first `tools/list` reply | 1.2 ms | 494 ms | 171 ms |
| Memory at that point (RSS) | 3.1 MiB | 166.3 MiB | 75.2 MiB |
| Store searched | Barbora.ee | Barbora.ee | Selver.ee |
| First live search (`piim`) | 387 ms | 265 ms | 520 ms |
| Subsequent searches, per reply | 134 ms | 158 ms | 285 ms |
| Total time waiting for the next 10 replies | 1.46 s | 1.61 s | 2.92 s |
| Subsequent reply text (UTF-8) | 4.35 kB | 1.72 kB | 15.00 kB |
| `add_to_cart` calls for 20 distinct Barbora products | 1 | 20 | 1 + browser script |
| Browser needed for Barbora login | No | Yes | Yes |

Five fresh starts per server over stdio. Each time I searched the same 11 Estonian
terms while signed out, asking for up to 20 products and rotating which server went first.
Numbers are medians across the five runs, with per-reply time and size taken across
all 50 follow-up searches per server.

`barbora-ee-mcp` answered the first search faster. Ours had a 24 ms edge on
follow-ups. `selver-mcp` couldn't read Barbora's search page, so I timed it on
Selver.ee. Live timings include the store and network. Cart calls are based on
the tool schemas. No groceries were ordered.

## Development

The server uses eight workers for stdio and accepts up to 64 HTTP connections.
It implements MCP and HTTP/1.1 directly. It uses `rustls` and `webpki-roots` for TLS,
`httpdate` for cookie expiration, `serde_json` for JSON, and `subtle` for access key checks.

- `src/barbora/` handles catalogue, cart, order and session requests.
- `src/mcp/` defines the tools and answers MCP over stdio and Streamable HTTP.
- `src/http/` is a small HTTP/1.1 client and server.
- `src/config.rs` reads environment settings and validates server startup.
- `tests/` holds tests and fixtures.

```sh
cargo fmt --all -- --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
```

Release archives and the Docker image use `cargo build --profile dist`,
which trades build time for a smaller binary.

Tests run offline with fixtures and a loopback mock. Barbora's storefront
can change independently. Check read-only tools before testing real writes.

Version tags matching `v*` build Linux x64, Windows x64, macOS Intel and
Apple Silicon archives with SHA-256 checksums. [MIT license](LICENSE).
