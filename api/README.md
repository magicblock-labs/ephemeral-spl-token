# SPL Tokens API

REST API for SPL token transactions and USDC checkouts on MagicBlock Ephemeral Rollups. It supports [x402 v2](https://x402.org/) and [MPP](https://mpp.dev/) through custom MagicBlock payment methods, so merchants can sell API access, credits and other products using already-delegated USDC.

For API-only merchant registration, delegated-USDC checkout and reusable payment links, see [Payment checkouts](./PAYMENTS.md). The [x402](./PAYMENTS.md#x402) and [MPP](./PAYMENTS.md#mpp) integrations have separate routes and examples over shared payment state.

This project is designed to:

- run on a Cloudflare Worker
- be easy to test locally with `wrangler dev`
- expose a small, documented REST surface
- return serialized transactions that a client can complete, sign, and send

The API uses the published SDK package:

- `@magicblock-labs/ephemeral-rollups-sdk@0.17.1`

## What The API Does

The API exposes:

- `POST /v1/spl/deposit`
- `POST /v1/spl/withdraw`
- `POST /v1/spl/transfer`
- `POST /v1/spl/stealth-pool`
- `GET /v1/spl/stealth-pool`
- `GET /v1/spl/balance`
- `GET /v1/spl/private-balance`
- `GET /v1/spl/challenge`
- `POST /v1/spl/login`
- `GET /v1/swap/quote`
- `POST /v1/swap/swap`
- `POST /v1/transaction/send`
- `GET /mcp`
- `POST /mcp`
- `GET /.well-known/mcp.json`

Transaction endpoints return a serialized Solana transaction (legacy or v0) as base64, unsigned or partially signed by the gasless sponsor, plus metadata such as:

- `sendTo`: where the client should submit the signed transaction, `"base"` or `"ephemeral"`
- `from`: transfer-only balance source, matching the request `fromBalance`
- `recentBlockhash`
- `lastValidBlockHeight`
- `requiredSigners`: all required signer public keys, including the sponsor when its signature is already present

For sponsored transactions, the owner adds their signature while preserving the sponsor signature and the transaction message, including its blockhash.

Important behavior:

- `deposit` is a REST wrapper around the SDK `delegateSpl(...)` flow
- when a route needs `validator` and it is omitted, the API resolves it from the selected ephemeral RPC via `getIdentity`
- `deposit`, `withdraw`, and `transfer` generate `shuttleId` server-side
- `deposit` always uses `escrowIndex = 0`
- `withdraw` uses `withdrawSpl(...)`
- `transfer` uses `transferSpl(...)`
- stealth handles are derived exactly as provided from UTF-8 bytes and capped at 255 bytes; handles over 64 bytes use a bounded hash seed for PDA derivation
- `transfer` accepts an initialized stealth handle in `to` and uses the derived stealth-pool PDA as the virtual destination owner
- every SPL endpoint accepts an optional `cluster` parameter
- `cluster=mainnet` uses `BASE_RPC_URL` and `EPHEMERAL_RPC_URL`
- `cluster=devnet` uses `BASE_DEVNET_RPC_URL` and `EPHEMERAL_DEVNET_RPC_URL`
- `cluster=mainnet-private` uses `BASE_RPC_URL` and `EPHEMERAL_TEE_RPC_URL`
- `cluster=devnet-private` uses `BASE_DEVNET_RPC_URL` and `EPHEMERAL_DEVNET_TEE_RPC_URL`
- any other valid `cluster` value is treated as a custom RPC URL and used only for the base RPC, while the configured ephemeral RPC is kept
- when `cluster` is omitted, the request runs on the rollup that already holds its account (see [Cluster routing](#cluster-routing))
- the API fetches the recent blockhash itself
- if `fromBalance` is `"base"`, the blockhash is fetched from the base RPC
- if `fromBalance` is `"ephemeral"`, the blockhash is fetched from the ephemeral RPC
- `getBalance` reads the owner ATA on the base RPC
- `getPrivateBalance` returns `0` when the owner's eATA is undelegated and returns an error when it is delegated to another validator

## Stack

- [Hono](https://hono.dev/)
- `@hono/zod-openapi`
- Scalar API Reference
- Cloudflare Workers via Wrangler
- `@solana/web3.js`
- `@magicblock-labs/ephemeral-rollups-sdk`

## Project Layout

- [src/app.ts](./src/app.ts): app composition
- [src/lib/solana.ts](./src/lib/solana.ts): SDK integration, transaction building, RPC logic
- [src/routes/mcp.route.ts](./src/routes/mcp.route.ts): MCP server endpoint and tool registration
- [src/routes/spl/spl.routes.ts](./src/routes/spl/spl.routes.ts): OpenAPI route definitions
- [src/routes/spl/spl.schemas.ts](./src/routes/spl/spl.schemas.ts): request and response schemas
- [src/routes/spl/spl.handlers.ts](./src/routes/spl/spl.handlers.ts): route handlers
- [src/app.test.ts](./src/app.test.ts): local tests

## Prerequisites

- Node.js 18+ recommended
- Yarn 1.x available

## Environment Variables

Copy the example file:

```bash
cp .dev.vars.example .dev.vars
```

Variables:

- `BASE_RPC_URL`: mainnet base Solana RPC used when `cluster` is omitted or set to `mainnet`
- `EPHEMERAL_RPC_URL`: mainnet ephemeral RPC used when `cluster` is omitted or set to `mainnet`
- `BASE_DEVNET_RPC_URL`: devnet base Solana RPC used when `cluster=devnet`
- `EPHEMERAL_DEVNET_RPC_URL`: devnet ephemeral RPC used when `cluster=devnet`
- `EPHEMERAL_TEE_RPC_URL`: mainnet TEE ephemeral RPC used when `cluster=mainnet-private`
- `EPHEMERAL_DEVNET_TEE_RPC_URL`: devnet TEE ephemeral RPC used when `cluster=devnet-private`
- `TRANSFER_QUEUE_CRANK_RPC_URL`: optional RPC used only to submit background transfer queue crank transactions for mainnet
- `TRANSFER_QUEUE_DEVNET_CRANK_RPC_URL`: optional RPC used only to submit background transfer queue crank transactions for devnet
- `METIS_SWAP_API_URL`: optional Triton Metis Swap API base URL, including your private token and the `/metis` suffix
- `PRIVATE_BASE_TO_BASE_TRANSFER_MAINNET_LOOKUP_TABLE`: optional mainnet LUT override for private `base -> base` transfers
- `PRIVATE_BASE_TO_BASE_TRANSFER_DEVNET_LOOKUP_TABLE`: optional devnet LUT override for private `base -> base` transfers
- `GASLESS_SPONSOR_SECRET_KEY`: optional JSON-encoded sponsor secret key array for gasless deposits, withdrawals, and transfers
- `CORS_ORIGIN`: CORS origin, `*` by default

Example:

```dotenv
BASE_RPC_URL=https://rpc.magicblock.app/mainnet
EPHEMERAL_RPC_URL=https://mainnet.magicblock.app
BASE_DEVNET_RPC_URL=https://rpc.magicblock.app/devnet
EPHEMERAL_DEVNET_RPC_URL=https://devnet-tee.magicblock.app
EPHEMERAL_TEE_RPC_URL=https://mainnet-tee.magicblock.app
EPHEMERAL_DEVNET_TEE_RPC_URL=https://devnet-tee.magicblock.app
# TRANSFER_QUEUE_CRANK_RPC_URL=
# TRANSFER_QUEUE_DEVNET_CRANK_RPC_URL=
METIS_SWAP_API_URL=https://<endpoint>.rpcpool.com/<private_token>/metis
PRIVATE_BASE_TO_BASE_TRANSFER_MAINNET_LOOKUP_TABLE=54M1BrqVSg1UGTmhH44gQPsPVyuMpmcVBkaY2wYNSVZB
PRIVATE_BASE_TO_BASE_TRANSFER_DEVNET_LOOKUP_TABLE=E26JGdRsdKkGe6oRU4Un24agZjBF2Bg9z1ctfZByETRo
# GASLESS_SPONSOR_SECRET_KEY=
CORS_ORIGIN=*
```

## Run Locally

Install dependencies:

```bash
yarn install
```

Create local env:

```bash
cp .dev.vars.example .dev.vars
```

If you see `CONFIG_ERROR`, check that `.dev.vars` exists in this directory and contains `BASE_RPC_URL` and `EPHEMERAL_RPC_URL`. If you use `cluster=devnet`, also set `BASE_DEVNET_RPC_URL` and `EPHEMERAL_DEVNET_RPC_URL`. If you use `cluster=mainnet-private` or `cluster=devnet-private`, also set `EPHEMERAL_TEE_RPC_URL` or `EPHEMERAL_DEVNET_TEE_RPC_URL`.

Start the worker locally:

```bash
yarn dev
```

Wrangler will start the worker locally, typically on:

- `http://127.0.0.1:8787`

Useful routes:

- `GET /health`
- `GET /doc`
- `GET /reference`
- `GET /v1/swap/quote`
- `POST /v1/swap/swap`
- `GET /mcp`
- `POST /mcp`
- `GET /.well-known/mcp.json`

Examples:

```bash
curl http://127.0.0.1:8787/health
curl http://127.0.0.1:8787/doc
curl http://127.0.0.1:8787/reference
```

## Scripts

- `yarn dev`: start local worker development server
- `yarn build`: TypeScript check
- `yarn typecheck`: TypeScript check
- `yarn test`: run Vitest suite
- `yarn deploy`: deploy with Wrangler, uploading Worker secrets from `.prod.vars`
- `yarn create:private-transfer-lut -- [options]`: create a reusable address lookup table for private `base -> base` transfers covering SOL, USDC, and USDT

## Private Transfer LUT Script

The repo includes [scripts/create-private-transfer-lut.js](./scripts/create-private-transfer-lut.js) for creating a reusable lookup table for private `base -> base` transfers.

Defaults:

- loads RPC URLs from `.dev.vars`
- targets `mainnet` unless `--cluster devnet` is passed
- resolves validators from both the regular and TEE ephemeral RPCs for the selected base cluster unless `--validator` is provided
- accepts multiple `--validator` values, either repeated or comma-separated
- includes SOL, USDC, and USDT mint-specific accounts for every resolved validator, including queue ATA/eATA and queue permission/eATA permission PDAs, plus the shared program/global accounts
- leaves the LUT mutable by default; pass `--freeze` to freeze it after extending

After the script succeeds, copy the `lookupTable` value from its JSON output into `PRIVATE_BASE_TO_BASE_TRANSFER_LOOKUP_TABLES` in `src/lib/solana.ts`, or set the matching `PRIVATE_BASE_TO_BASE_TRANSFER_MAINNET_LOOKUP_TABLE` or `PRIVATE_BASE_TO_BASE_TRANSFER_DEVNET_LOOKUP_TABLE` worker env var before redeploying. Until one of those is updated, the API will not use the new LUT.

Examples:

```bash
yarn create:private-transfer-lut -- --cluster mainnet
yarn create:private-transfer-lut -- --cluster devnet
yarn create:private-transfer-lut -- --cluster mainnet --freeze
```

Useful overrides:

```bash
yarn create:private-transfer-lut -- \
  --cluster mainnet \
  --payer ~/.config/solana/id.json \
  --authority ~/.config/solana/lut-authority.json \
  --validator <VALIDATOR_PUBKEY> \
  --validator <TEE_VALIDATOR_PUBKEY>
```

## API Documentation

When the app is running locally:

- OpenAPI JSON: `http://127.0.0.1:8787/doc`
- Scalar reference UI: `http://127.0.0.1:8787/reference`
- MCP info: `http://127.0.0.1:8787/mcp`
- MCP endpoint: `POST http://127.0.0.1:8787/mcp`
- MCP discovery: `http://127.0.0.1:8787/.well-known/mcp.json`

## MCP Server

The worker also exposes a stateless MCP server at:

- `GET /mcp`: human-friendly info document
- `POST /mcp`: MCP Streamable HTTP endpoint
- `GET /.well-known/mcp.json`: discovery document

Exposed MCP tools:

- `spl.deposit`
- `spl.withdraw`
- `spl.transfer`
- `spl.getBalance`
- `spl.getPrivateBalance`

The MCP tools reuse the same transaction and balance builders as the REST API, so the behavior and validation stay aligned.

Implementation details:

- each `POST /mcp` request creates a fresh `McpServer`, connects it to `WebStandardStreamableHTTPServerTransport`, handles the JSON-RPC exchange, then closes it
- the transport is configured with `sessionIdGenerator: undefined` and `enableJsonResponse: true`
- this server is stateless, so it does not issue or require `mcp-session-id` headers
- normal browsers can open `GET /mcp` to see how to connect
- MCP clients should use `POST /mcp`
- for compatibility with Streamable HTTP clients, `GET /mcp` returns `405` when the request asks for `text/event-stream`
- `POST /mcp` works with `Accept: application/json` and `Content-Type: application/json`

`GET /mcp` example:

```bash
curl http://127.0.0.1:8787/mcp
```

```json
{
  "name": "spl-private-payments-api",
  "version": "0.1.0",
  "transport": "streamable-http",
  "mode": "stateless-json-response",
  "endpoint": "http://127.0.0.1:8787/mcp",
  "discovery": "http://127.0.0.1:8787/.well-known/mcp.json",
  "methods": [
    "POST"
  ],
  "inspector": {
    "transport": "Streamable HTTP",
    "url": "http://127.0.0.1:8787/mcp"
  },
  "tools": [
    {
      "name": "spl.deposit",
      "description": "Build a base-chain deposit transaction using delegateSpl(...), unsigned or partially signed by the gasless sponsor."
    },
    {
      "name": "spl.withdraw",
      "description": "Build a base-chain withdrawal transaction, unsigned or partially signed by the gasless sponsor."
    },
    {
      "name": "spl.transfer",
      "description": "Build an unsigned SPL transfer transaction using transferSpl(...)."
    },
    {
      "name": "spl.getBalance",
      "description": "Read the owner ATA balance on the base RPC."
    },
    {
      "name": "spl.getPrivateBalance",
      "description": "Read the private balance when the eATA is delegated to the ephemeral RPC."
    }
  ]
}
```

Example with the official TypeScript MCP client:

```ts
import { Client } from "@modelcontextprotocol/sdk/client/index.js";
import { StreamableHTTPClientTransport } from "@modelcontextprotocol/sdk/client/streamableHttp.js";

const client = new Client({
  name: "local-example",
  version: "1.0.0",
});

const transport = new StreamableHTTPClientTransport(
  new URL("http://127.0.0.1:8787/mcp"),
);

await client.connect(transport);

const tools = await client.listTools();
const result = await client.callTool({
  name: "spl.getBalance",
  arguments: {
    address: "Bt9oNR5cCtnfuMmXgWELd6q5i974PdEMQDUE55nBC57L",
    mint: "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
  },
});
```

Manual HTTP flow for this implementation:

1. Initialize:

```bash
curl -X POST http://127.0.0.1:8787/mcp \
  -H 'content-type: application/json' \
  -H 'accept: application/json' \
  -d '{
    "jsonrpc": "2.0",
    "id": 1,
    "method": "initialize",
    "params": {
      "protocolVersion": "2025-11-25",
      "capabilities": {},
      "clientInfo": {
        "name": "curl-example",
        "version": "1.0.0"
      }
    }
  }'
```

```json
{
  "jsonrpc": "2.0",
  "id": 1,
  "result": {
    "protocolVersion": "2025-11-25",
    "capabilities": {
      "tools": {
        "listChanged": true
      }
    },
    "serverInfo": {
      "name": "spl-private-payments-api",
      "version": "0.1.0"
    }
  }
}
```

1. Send `notifications/initialized`:

```bash
curl -i -X POST http://127.0.0.1:8787/mcp \
  -H 'content-type: application/json' \
  -H 'accept: application/json' \
  -H 'mcp-protocol-version: 2025-11-25' \
  -d '{
    "jsonrpc": "2.0",
    "method": "notifications/initialized"
  }'
```

This returns `HTTP 202` with no body.

1. Call a tool:

```bash
curl -X POST http://127.0.0.1:8787/mcp \
  -H 'content-type: application/json' \
  -H 'accept: application/json' \
  -H 'mcp-protocol-version: 2025-11-25' \
  -d '{
    "jsonrpc": "2.0",
    "id": 3,
    "method": "tools/call",
    "params": {
      "name": "spl.deposit",
      "arguments": {
        "owner": "3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE",
        "amount": 1,
        "initIfMissing": true,
        "initAtasIfMissing": true,
        "initVaultIfMissing": true,
        "idempotent": true
      }
    }
  }'
```

```json
{
  "jsonrpc": "2.0",
  "id": 3,
  "result": {
    "content": [
      {
        "type": "text",
        "text": "Built an unsigned SPL deposit transaction."
      }
    ],
    "structuredContent": {
      "kind": "deposit",
      "version": "legacy",
      "transactionBase64": "AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABAAIDKmcfsS5XfSOLaLlaBHJry50iH2Ufk2TMz4STC2fHzIcFKkerg3q2DD3Yn8TISmGeKoxSLz+BiP7iQ4pYqXYXsgu8D8C7R8ovdMQRLpSrE8+jxjTl3BfqywPNGiPNfnh8eS+smowIxqKDcCjw5liNXQkkCbBSDCBDFwtrgCKqoQ0DAgEBBAECAwQCAQEEAgIDBAIBAQQDAgME",
      "sendTo": "base",
      "recentBlockhash": "9A4VhP8M8fQZxP4h7rB6mP6eM8w2pJkYh7QdZk7V4r2x",
      "lastValidBlockHeight": 284512337,
      "instructionCount": 3,
      "requiredSigners": [
        "3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE"
      ],
      "validator": "MAS1Dt9qreoRMQ14YQuhg8UTZMMzDdKhmkZMECCzk57"
    }
  }
}
```

### MCP Inspector

You can test this server with the official MCP Inspector.

1. Start the worker locally:

```bash
yarn dev
```

1. In another terminal, start Inspector:

```bash
npx @modelcontextprotocol/inspector
```

1. Open the Inspector UI, usually at:

```text
http://127.0.0.1:6274
```

1. Use these connection settings:

- Transport: `Streamable HTTP`
- URL: `http://127.0.0.1:8787/mcp`

1. Connect, then use `tools/list` or call:

- `spl.deposit`
- `spl.withdraw`
- `spl.transfer`
- `spl.getBalance`
- `spl.getPrivateBalance`

## Request Conventions

- Public keys are base58 strings
- `cluster` is optional:
  - use `mainnet` to use `BASE_RPC_URL` and `EPHEMERAL_RPC_URL`
  - use `devnet` to use `BASE_DEVNET_RPC_URL` and `EPHEMERAL_DEVNET_RPC_URL`
  - use `mainnet-private` to use `BASE_RPC_URL` and `EPHEMERAL_TEE_RPC_URL`
  - use `devnet-private` to use `BASE_DEVNET_RPC_URL` and `EPHEMERAL_DEVNET_TEE_RPC_URL`
  - use any other valid http(s) URL to override only the base RPC and keep the configured ephemeral RPC
  - omit it to let the API pick the rollup that already holds the request's account (see [Cluster routing](#cluster-routing))
- auth (`/v1/spl/challenge`, `/v1/spl/login`) requires a `-private` cluster; tokens are scoped per validator, so a balance held by a private rollup can only be read with a token from its `-private` login
- amount encoding depends on the route:
  - deposit, withdraw, and transfer: integer JSON values with minimum `1`, for example `1` or `1000000`
- do not send UI-decimal token strings like `"1.5"`
- blockhash is not part of the request

### Cluster routing

A token balance lives on one validator at a time: the one its eATA is delegated to. Building a request for another validator fails, so when `cluster` is omitted the API runs the request where its account already is:

1. on the rollup of the request's `validator`, when it names one
2. else on the rollup of the validator the account is delegated to on the base layer
3. else on the rollup where the account's Magic ATA holds tokens
4. else on the default cluster (`CLUSTER`, which is `mainnet` unless configured otherwise)

The choice is between the public and the private ephemeral RPC of the default network, so it needs both configured at distinct endpoints (`EPHEMERAL_RPC_URL` and `EPHEMERAL_TEE_RPC_URL` on mainnet; URLs that differ only in form, such as a trailing slash, are the same endpoint). The TEE validator belongs to the private rollup and every other validator to the public one; an account delegated to a validator of another region is not served and fails as it did before. With a single rollup configured, nothing is looked up and the default cluster is used.

Step 3 is best-effort. A private rollup only shows a Magic ATA to a bearer token entitled to read it, so send the owner's token with the request (`deposit` accepts one for this purpose), and a rollup that cannot be read counts as empty: the request then takes the default cluster, as it did before routing.

The account each request follows:

| Request | Account |
| --- | --- |
| `deposit`, `withdraw`, `private-balance` | the owner's balance |
| `transfer` from `ephemeral` | the sender's balance |
| private `transfer` from `base` to `ephemeral` | the recipient's balance |
| private `transfer` from `base` to `base` | the stealth pool when `to` is one, by handle or by address, then the sender's balance |
| `stealth-pool` update | the stealth pool |
| `transaction/send` to `ephemeral` | the rollup that issued the transaction's blockhash |

Notes:

- a named `cluster` pins the request to it: nothing is looked up, and a request for accounts delegated to another validator fails as it always did
- the response says where the transaction was built: `validator`, plus `sendRpcEndpoint` when it must be sent to an ephemeral RPC. `POST /v1/transaction/send` without `cluster` finds that rollup by the transaction's blockhash, and sends the transaction nowhere unless exactly one rollup recognizes it. A rollup that cannot be reached counts as not recognizing it, so an outage of one does not block sends to the other
- auth is not routed. `challenge` and `login` use the named cluster, or the default one, and a private rollup only honours the tokens it issued: to read a balance it holds, log in with its `-private` cluster
- a bearer token never goes to a rollup the API knows to be public: the public URL of a network whose TEE it reaches at another endpoint. That holds however the request gets there (its cluster, a `sendRpcEndpoint` from either network, a custom base RPC, or the endpoint an undelegation resolves to). The public rollup does not authenticate, so the API does not forward the token to it and reports `confirmationRequiresAuthToken: false` for a transaction sent there

## Response Contract

Transaction routes return:

```json
{
  "kind": "transfer",
  "version": "legacy",
  "transactionBase64": "AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA...",
  "sendTo": "ephemeral",
  "from": "ephemeral",
  "recentBlockhash": "9A4VhP8M8fQZxP4h7rB6mP6eM8w2pJkYh7QdZk7V4r2x",
  "lastValidBlockHeight": 123456,
  "instructionCount": 2,
  "requiredSigners": [
    "Bt9oNR5cCtnfuMmXgWELd6q5i974PdEMQDUE55nBC57L"
  ],
  "validator": "11111111111111111111111111111111"
}
```

The expected client flow is:

1. call the API
2. decode `transactionBase64`
3. optionally adjust the transaction if your client needs to
4. sign with the required wallet(s)
5. submit the signed transaction with `POST /v1/transaction/send`, or send to the RPC indicated by `sendTo`

## Endpoints

### `POST /v1/transaction/send`

Submits a signed serialized transaction to the base or ephemeral RPC selected by `sendTo`. An ephemeral transaction sent without `cluster` and `sendRpcEndpoint` goes to the rollup it was built for, and is rejected unless exactly one rollup recognizes its blockhash (see [Cluster routing](#cluster-routing)).
The response includes `confirmationRpcEndpoint`; when `confirmationRequiresAuthToken` is `true`, use the same bearer token for client-side confirmation instead of logging or storing a tokenized URL.

Example:

```bash
curl -X POST http://127.0.0.1:8787/v1/transaction/send \
  -H 'content-type: application/json' \
  -d '{
    "transactionBase64": "AQAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAABAA==",
    "sendTo": "base"
  }'
```

### `POST /v1/spl/deposit`

Builds a base-chain deposit transaction, unsigned or partially signed by the sponsor when `gasless: true`.

This wraps the SDK `delegateSpl(...)` flow.

Example:

```bash
curl -X POST http://127.0.0.1:8787/v1/spl/deposit \
  -H 'content-type: application/json' \
  -d '{
    "owner": "3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE",
    "amount": 1,
    "initIfMissing": true,
    "initAtasIfMissing": true,
    "initVaultIfMissing": true,
    "idempotent": true
  }'
```

Notes:

- if `cluster` is omitted, the API deposits on the rollup that already holds the owner's balance, and on `mainnet` for a new owner (see [Cluster routing](#cluster-routing))
- if `mint` is omitted, the API uses Solana USDC on mainnet: `EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v`; on devnet it uses devnet USDC: `4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU`
- `amount` is an integer JSON value with minimum `1`, not a string
- if `validator` is omitted, the API resolves it from the selected ephemeral RPC via `getIdentity`
- `shuttleId` is generated internally
- `escrowIndex` is fixed to `0` and is not part of the public request body
- `gasless` is optional; see [Gasless deposits and withdrawals](#gasless-deposits-and-withdrawals)

Relevant fields:

- `owner`
- `cluster`
- `mint`
- `amount`
- `validator`
- `initIfMissing`
- `initVaultIfMissing`
- `initAtasIfMissing`
- `idempotent`
- `gasless`

### `POST /v1/spl/withdraw`

Withdraws SPL tokens from an ephemeral rollup back to Solana. The base-chain transaction is unsigned or partially signed by the sponsor when `gasless: true`. `amount` is an integer JSON value with minimum `1`. If `cluster` is omitted, the API withdraws from the rollup that holds the owner's balance (see [Cluster routing](#cluster-routing)).

Example:

```bash
curl -X POST http://127.0.0.1:8787/v1/spl/withdraw \
  -H 'content-type: application/json' \
  -d '{
    "owner": "OWNER_PUBKEY",
    "mint": "MINT_PUBKEY",
    "amount": 1000000,
    "idempotent": true
  }'
```

Relevant fields:

- `owner`
- `cluster`
- `mint`
- `amount`
- `validator`
- `initIfMissing`
- `initAtasIfMissing`
- `escrowIndex`
- `idempotent`
- `gasless`
- `feeBalance`

#### Gasless deposits and withdrawals

Add `"gasless": true` to either request to use the configured sponsor for transaction fees and instruction payer costs. Omitting it or setting it to `false` preserves the existing flow. Both endpoints still return `sendTo: "base"`, with the sponsor signature already present; the owner must also sign.

- Mainnet and `mainnet-private` support USDC (`EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v`) and USDT (`Es9vMFrzaCERmJfrF4H2FYD4KCoNkY11McCe8BenwNYB`). Devnet and `devnet-private` support devnet USDC (`4zMMC9srt5Ri5X14GAgXhaHii3GnPAEERYPJgZJDncDU`).
- The requested `amount` must be at least `500000` (0.5 USDC/USDT). It remains the deposit or withdrawal amount.
- A relay fee of `200000` (0.2 USDC/USDT) in the same mint is charged upfront from the owner's existing base-chain ATA to the sponsor ATA. For a deposit of 1 USDC, the wallet needs 1.2 USDC. For a withdrawal of 1 USDC, the wallet needs 0.2 USDC on the base chain and 1 USDC in the ephemeral balance; the relay fee cannot come from the pending withdrawal proceeds.
- `GASLESS_SPONSOR_SECRET_KEY` must be configured, and the sponsor ATA for the selected mint must already exist. The sponsor must have SOL for transaction fees and instruction payer costs.
- Sponsored deposits and withdrawals reject custom clusters and off-curve owners. The configured sponsor address is never accepted as a transaction account, regardless of whether `gasless` is enabled.
- Sponsored responses include `fees.tokens: "200000"` for the owner-paid relay fee and `fees.lamports: "3000000"` for the sponsor-paid shuttle delegation fee, or `"0"` when `idempotent: false` skips the shuttle flow. These values exclude network transaction fees and account rent.

For shuttle flows (`idempotent` omitted or `true`), the relay fee is collected when the base-chain transaction succeeds, before asynchronous settlement completes; a later settlement failure does not automatically refund it.

#### Withdrawals paid from the ephemeral balance

With `"gasless": true, "feeBalance": "ephemeral"`, a withdrawal needs no SOL, tokens, or ATA on the base chain: the sponsor also creates the owner's base ATA, and the relay fee is deducted from `amount` inside the ephemeral rollup (instruction 37), in the same ER transaction that funds the shuttle. The owner receives `amount - 200000`; the fee lands in the mint's transfer-queue vault, like private-transfer fees. Requires the shuttle flow (`idempotent` omitted or `true`) and a readable ephemeral balance of at least `amount`, otherwise it fails with `INSUFFICIENT_EPHEMERAL_BALANCE`. Each request uses its own shuttle; one whose amount the ephemeral balance no longer covers when it runs fails in the rollup and leaves that balance untouched.

### `POST /v1/spl/transfer`

Builds an unsigned transfer transaction using `transferSpl(...)`. `amount` is an integer JSON value with minimum `1`. If `cluster` is omitted, the API builds the transfer for the rollup that holds the balance it moves (see [Cluster routing](#cluster-routing)).

The API automatically decides:

- which blockhash to use
- whether the client should send to the base RPC or ephemeral RPC

`initVaultIfMissing` is optional and defaults to `false`. Private `base -> base` transfers may return a v0 transaction when a useful lookup table is configured; pass `legacy: true` to force legacy serialization.

The returned `sendTo` value is:

- `"base"` when `fromBalance` is `"base"`
- `"ephemeral"` when `fromBalance` is `"ephemeral"`

Transfer responses also include `from`, which mirrors the request `fromBalance`, and `fees`.
`fees.lamports` and `fees.tokens` are total fee strings and return `"0"` when that fee type is not charged. `fees.tokens` uses mint base units. Private `base -> base` transfers report the on-chain private-transfer token fee and shuttle setup lamport fee. Platform fees and gasless relay fees are added to `fees.tokens` only when charged.

When `to` is not a Solana public key, the API treats it as a stealth handle. The handle must be initialized through `/v1/spl/stealth-pool`; the API derives the stealth-pool PDA, verifies that the base account exists, and builds a private `base -> base` transfer to that PDA. Stealth handle transfers require `visibility: "private"`, `fromBalance: "base"`, and `toBalance: "base"`; those are the defaults when omitted.

Example:

```bash
curl -X POST http://127.0.0.1:8787/v1/spl/transfer \
  -H 'content-type: application/json' \
  -d '{
    "from": "FROM_OWNER_PUBKEY",
    "to": "TO_OWNER_PUBKEY",
    "mint": "MINT_PUBKEY",
    "amount": 500000,
    "visibility": "private",
    "fromBalance": "base",
    "toBalance": "base",
    "memo": "Order #1042",
    "minDelayMs": "0",
    "maxDelayMs": "0",
    "gasless": true
  }'
```

Stealth handle transfer:

```bash
curl -X POST http://127.0.0.1:8787/v1/spl/transfer \
  -H 'content-type: application/json' \
  -d '{
    "from": "FROM_OWNER_PUBKEY",
    "to": "john.doe@magicblock.id",
    "mint": "MINT_PUBKEY",
    "amount": 5000000,
    "minDelayMs": "0",
    "maxDelayMs": "0"
  }'
```

Supported transfer combinations currently exposed by the SDK path used here:

- `base -> base` with `public`
- `base -> base` with `private`
- `base -> ephemeral` with `private`
- `ephemeral -> ephemeral` with `public`
- `ephemeral -> ephemeral` with `private`
- `ephemeral -> base` with `private`

Unsupported combinations return `400` with:

- `code: "UNSUPPORTED_TRANSFER_ROUTE"`

Private transfer validation:

- `minDelayMs` defaults to `"0"`
- `maxDelayMs` defaults to `"0"` and follows `minDelayMs` when only `minDelayMs` is set
- `split` defaults to `1`
- `minDelayMs` must be an integer string
- `maxDelayMs` must be an integer string
- `split` must be an integer between `1` and `15`
- `split` cannot exceed the transfer amount after platform-fee adjustment
- if both delays are present, `maxDelayMs >= minDelayMs`
- the recipient's base-chain associated token account (ATA) is created by the program only for `base -> base` private transfers, whose setup fee prepays exactly one ATA; it is created by the first delivered split. With a stealth pool that has `splitAcrossKeys`, splits routed to other keys need an existing ATA for the mint. `ephemeral -> base` private transfers never create it. A token split addressed to an owner without an ATA for the mint is refunded to the sender's ATA, which must exist. Native SOL sent to a system-owned wallet is delivered as lamports and needs no ATA

Platform fee validation:

- `platformFeeBps` is optional and defaults to `0`
- `platformFeeBps` must be an integer between `0` and `10000`
- when `platformFeeBps` is greater than `0`, `platformFeeAccount` is required
- `platformFeeAccount` must be a **token account** for the transferred mint — not the fee collector's wallet address. For a USDC transfer this is the collector's USDC ATA (e.g. `getAssociatedTokenAddressSync(usdcMint, feeCollectorWallet)`); for native SOL transfers the fee is paid in wrapped SOL, so it must be the collector's WSOL ATA
- the token account is **expected to already exist on-chain** (initialized). The API does **not** check this: it only validates that the value is a well-formed public key, so a wallet address, an uninitialized ATA, or a token account for a different mint still returns `200`, and the built transaction then fails at simulation with an SPL Token error (`InvalidAccountData` or `MintMismatch`)
- platform fees are supported only when `fromBalance` is `"base"`
- with `exactOut: true`, the recipient receives `amount` and the sender pays `amount + platformFee`
- with `exactOut: false`, the sender pays `amount` and the recipient receives `amount - platformFee`

Gasless transfer validation:

- `gasless` is optional and defaults to `false`
- when `gasless` is `true`, `GASLESS_SPONSOR_SECRET_KEY` must be configured
- the configured sponsor becomes the transaction fee payer and signs the transaction
- the API prepends a 0.2 USDC/USDT relay-fee token transfer from the sender to the sponsor ATA
- gasless transfers require a mainnet or devnet cluster (including private clusters); custom cluster URLs are unsupported
- gasless transfers require an approved stablecoin mint: mainnet USDC, mainnet USDT, or devnet USDC
- gasless transfers must be at least 0.5 USDC/USDT
- gasless transfers reject requests referencing the configured sponsor address (which is also rejected in non-gasless requests)
- if `from` is an off-curve PDA owner, `gasless: true` is ignored because gasless transfers require a supported wallet sender

Relevant fields:

- `from`
- `to` public key or initialized stealth handle
- `cluster`
- `mint`
- `amount`
- `visibility`
- `fromBalance`
- `toBalance`
- `validator`
- `initIfMissing`
- `initAtasIfMissing`
- `initVaultIfMissing`
- `memo`
- `minDelayMs`
- `maxDelayMs`
- `split`
- `exactOut`
- `platformFeeBps`
- `platformFeeAccount`
- `gasless`
- `legacy`

### `POST /v1/spl/stealth-pool`

Builds an unsigned base-chain transaction that initializes or updates a stealth pool. The caller provides the exact handle string, payer, authority, and 1 to 10 destination owner keys.

The API does not canonicalize the handle. For example, `John.Doe@magicblock.id` and `john.doe@magicblock.id` derive different pools. The update transaction stores the exact handle bytes in the stealth-pool PDA for off-chain display/lookup, capped at 255 UTF-8 bytes.

Temporary integration note: this setup transaction is currently built for base so the end-to-end handle flow can be exercised without ER auth. The ER is expected to read/clone the pool state for private transfer resolution.

```bash
curl -X POST http://127.0.0.1:8787/v1/spl/stealth-pool \
  -H 'content-type: application/json' \
  -d '{
    "payer": "PAYER_PUBKEY",
    "authority": "AUTHORITY_PUBKEY",
    "handle": "john.doe@magicblock.id",
    "destinations": ["DESTINATION_OWNER_PUBKEY"],
    "splitAcrossKeys": false
  }'
```

Response includes:

- `stealthPool`: derived PDA
- normal unsigned transaction fields

### `GET /v1/spl/stealth-pool`

Derives the stealth-pool PDA for a handle and reports whether the base account exists. It does not return destination keys.

```bash
curl "http://127.0.0.1:8787/v1/spl/stealth-pool?handle=john.doe%40magicblock.id"
```

### `GET /v1/spl/balance`

Returns the owner ATA balance from the base RPC. If `cluster` is omitted, the API uses `mainnet`.

Example:

```bash
curl "http://127.0.0.1:8787/v1/spl/balance?address=Bt9oNR5cCtnfuMmXgWELd6q5i974PdEMQDUE55nBC57L&mint=EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
```

Response shape:

```json
{
  "address": "Bt9oNR5cCtnfuMmXgWELd6q5i974PdEMQDUE55nBC57L",
  "mint": "EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v",
  "ata": "3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE",
  "location": "base",
  "balance": "1000000"
}
```

### `GET /v1/spl/private-balance`

Returns the owner private balance from the ephemeral RPC only when the owner's eATA is delegated to the selected ephemeral RPC. Returns `0` when the eATA is undelegated and an error when it is delegated to another validator. If `cluster` is omitted, the API reads the rollup that holds the balance (see [Cluster routing](#cluster-routing)) and reports it in `delegation`.

Example:

```bash
curl "http://127.0.0.1:8787/v1/spl/private-balance?address=Bt9oNR5cCtnfuMmXgWELd6q5i974PdEMQDUE55nBC57L&mint=EPjFWdd5AufqSSqeM2qN1xzybapC8G4wEGGkZwyTDt1v"
```

Note:

- returns `0` when the eATA delegation record is missing or delegated to another validator
- the response still reports the projected owner ATA address, not the delegation PDA

### `GET /v1/spl/challenge`

Returns a challenge string for the wallet to sign as the first step of the Private Ephemeral Rollup login flow. Requires `cluster=mainnet-private` or `cluster=devnet-private`; the auth service runs on the TEE validators only.

Example:

```bash
curl "http://127.0.0.1:8787/v1/spl/challenge?pubkey=3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE&cluster=mainnet-private"
```

Response:

```json
{
  "challenge": "Login to Query Filtering Service\nTimestamp: 1783914173\nUser: 3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE"
}
```

### `POST /v1/spl/login`

Verifies the wallet's signature over the challenge and returns a bearer token for auth-gated routes such as `/v1/spl/private-balance` and ephemeral-side transfers. Use the same `-private` cluster as the challenge request; tokens are scoped to the validator that issued them.

Example:

```bash
curl -X POST http://127.0.0.1:8787/v1/spl/login \
  -H 'content-type: application/json' \
  -d '{
    "cluster": "mainnet-private",
    "pubkey": "3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE",
    "challenge": "Login to Query Filtering Service\nTimestamp: 1783914173\nUser: 3rXKwQ1kpjBd5tdcco32qsvqUh1BnZjcYnS5kYrP7AYE",
    "signature": "<base58 signature of the challenge>"
  }'
```

Response:

```json
{
  "token": "<bearer token>"
}
```

Pass the token as `Authorization: Bearer <token>` on subsequent requests, keeping `cluster` set to the same `-private` value.

## Error Handling

The API uses JSON error responses. Typical cases:

- `400`: bad input, unsupported route combination, invalid key, invalid amount
- `404`: route not found
- `422`: schema validation error
- `500`: internal error
- `502`: upstream RPC error

Validation error example:

```json
{
  "error": {
    "code": "VALIDATION_ERROR",
    "message": "Request validation failed",
    "issues": [
      {
        "code": "invalid_format",
        "message": "Must be a base-unit integer string",
        "path": ["amount"]
      }
    ]
  }
}
```

## Local Verification

Current local verification commands:

```bash
yarn build
yarn test
```

The included test suite verifies:

- OpenAPI document exposure
- deposit transaction generation
- ephemeral blockhash selection for ephemeral transfers
- unsupported transfer route handling
- base vs private balance routing

## Notes

- Transaction-builder endpoints return unsigned transactions or transactions partially signed by the gasless sponsor
- The client is responsible for adding the owner's signature before submission while preserving any sponsor signature
- The API serializes legacy `Transaction` by default; private `base -> base` transfers may return a v0 transaction when a useful lookup table is configured
- `transfer` prepends a noop instruction to preserve the same behavior as the current app flow
