# Pharma DB

A high-performance pharmaceutical and pharmacokinetics service inspired by [`food-db`](file:///home/ego/Documents/swift-rp/food-db), built on **Axum**, **SeaORM**, and **SQLite FTS5**. It models compounds, formulations, scientific references, and pharmacokinetic calculation models derived from SteroidPlotter data.

## Features

- **Pharmacokinetic Formulations**: Full pharmacokinetic parameters ($t_{1/2}$, $C_{max}$, $T_{max}$, bioavailability, model type, data quality).
- **SteroidPlotter-Compatible Response**: Exact formulation response shape with unit-aware metrics.
- **Plotting & Simulation Engine**: Pharmacokinetic simulation endpoint (`/formulations/{id}/plot`) calculating time-series points $(t, C(t))$ and steady-state metrics using 1-compartment and Bateman 2-compartment absorption/elimination models.
- **Full Localization (`Accept-Language`)**: Support for `en`, `pt`, `es`, and `fr` across compound names, formulation types, and categories, complete with `Vary: Accept-Language`.
- **Fast Full-Text Search**: SQLite FTS5 index covering localized compound names, formulation types, synonyms, trade names (e.g. *Ozempic*, *Deca*, *Equipoise*, *Cytomel*, *Cialis*), and scientific literature.
- **HTTP Caching**: Strong `ETag` generation, `Cache-Control: public, max-age=60`, and conditional request handling (`304 Not Modified`).
- **OpenAPI & Scalar Documentation**: Interactive documentation UI served at `/docs` with raw schema at `/openapi.json`.

---

## API Endpoints

| Method | Path | Description |
|---|---|---|
| `GET` | `/health` | Health and database readiness check |
| `GET` | `/categories` | List all compound categories (Steroids, Peptides, SARMs, etc.) |
| `GET` | `/compounds` | List & search compounds with pagination and category filters |
| `POST` | `/compounds` | Create a compound (requires `pharma-admin`) |
| `GET` | `/compounds/{id}` | Get compound detail by ID or slug (e.g. `1` or `testosterone`) |
| `PATCH` | `/compounds/{id}` | Update a compound (requires `pharma-admin`) |
| `DELETE` | `/compounds/{id}` | Delete a compound and its formulations (requires `pharma-admin`) |
| `GET` | `/compounds/{id}/formulations` | List all formulations of a compound |
| `GET` | `/formulations` | Search and list formulations across all compounds |
| `POST` | `/formulations` | Create a formulation (requires `pharma-admin`) |
| `GET` | `/formulations/{id}` | Get detailed formulation parameters |
| `PATCH` | `/formulations/{id}` | Update a formulation (requires `pharma-admin`) |
| `DELETE` | `/formulations/{id}` | Delete a formulation (requires `pharma-admin`) |
| `GET` | `/formulations/{id}/sources` | Get scientific references and study links for a formulation |
| `GET` | `/formulations/{id}/plot` | Generate concentration curve points for plotting |
| `GET` | `/models` | List available pharmacokinetic calculation models |
| `GET` | `/sources` | List and search scientific literature and clinical studies |
| `GET` | `/docs` | Interactive Scalar API Reference |
| `GET` | `/openapi.json` | Generated OpenAPI 3.1 specification |

---

## Authorization

Reads are public; create, update and delete are guarded by forward auth. The reverse proxy (Caddy with caddy-security, Traefik, nginx `auth_request`, ...) authenticates the user and forwards the result as `Remote-Groups`; the API requires that header to contain `pharma-admin` and answers `403` otherwise. The proxy must overwrite `Remote-*` headers on every incoming request, otherwise a client could grant itself access by sending them directly.

The guard applies to every `POST`, `PUT`, `PATCH` and `DELETE` route, except the read-only simulation endpoints `POST /plot` and `POST /plot/cycle`, which compute a result without changing stored data.

### Mutation Examples

```bash
# Create a compound (a plain name goes to the request language; aliases feed search)
curl -X POST http://localhost:8083/compounds \
  -H 'Content-Type: application/json' \
  -H 'Remote-Groups: pharma-admin' \
  -d '{"slug":"testosterone-cypionate","category_id":1,"name":"Testosterone Cypionate","aliases":["Test C"]}'

# Add a translation: translatable fields accept a plain string (request
# language) or a keyed object for another locale
curl -X PATCH http://localhost:8083/compounds/testosterone-cypionate \
  -H 'Content-Type: application/json' \
  -H 'Remote-Groups: pharma-admin' \
  -d '{"name":{"i18n_key":"pt","translation":"Cipionato de Testosterona"}}'

# Update it: omitted fields are kept, `aliases` replace their set
curl -X PATCH http://localhost:8083/compounds/testosterone-cypionate \
  -H 'Content-Type: application/json' \
  -H 'Remote-Groups: pharma-admin' \
  -d '{"aliases":["Depo-Testosterone"]}'

# Create a formulation; explicit `null` in a PATCH clears a nullable column
curl -X POST http://localhost:8083/formulations \
  -H 'Content-Type: application/json' \
  -H 'Remote-Groups: pharma-admin' \
  -d '{"compound_id":1,"name":"Enanthate","half_life_days":7.19,"bioavailability":0.72,"model_name":"Advanced + Linear Regression","data_quality":"estimated"}'

# Delete
curl -X DELETE http://localhost:8083/formulations/1 \
  -H 'Remote-Groups: pharma-admin'
```

`400` is returned for invalid payloads (empty name, bad slug, unknown category or compound, half-life not positive, bioavailability outside 0..1, unsupported locale or data quality), `409` when a compound slug is already in use and `404` for missing records.

---

## Formulation Response Format

Calling `GET /formulations/1` returns:

```json
{
  "id": 1,
  "compound": {
    "id": 1,
    "name": "Testosterone",
    "category": "Steroids"
  },
  "formulation": {
    "name": "Enanthate",
    "half_life": {
      "value": 7.19,
      "unit": "days"
    },
    "cmax": {
      "value": 11.3095,
      "unit": null
    },
    "tmax": {
      "value": 1.3875,
      "unit": null
    },
    "bioavailability": 0.72
  },
  "model": {
    "name": "Advanced + Linear Regression",
    "version": null
  },
  "data_quality": "unverified",
  "sources": []
}
```

Passing `?include_sources=true` populates `sources` with the relevant scientific studies and PubMed citations.

---

## Plotting & Pharmacokinetic Simulation

Endpoint: `GET /formulations/{id}/plot`

Simulates concentration curves over time for single or recurring doses.

### Query Parameters
- `dose`: Administered dose in milligrams (default `100.0`)
- `interval`: Dosing interval in days (default `7.0` for once-weekly; `0.0` for a single dose)
- `days`: Total timeline in days (default `28.0`)
- `step_hours`: Step size in hours (default `4.0`)

### Example Response:
```json
{
  "formulation_id": 1,
  "compound_name": "Testosterone",
  "formulation_name": "Enanthate",
  "model": "Advanced + Linear Regression",
  "half_life_days": 7.19,
  "cmax_reference": 11.3095,
  "tmax_reference": 1.3875,
  "bioavailability": 0.72,
  "dose_mg": 250.0,
  "interval_days": 7.0,
  "duration_days": 28.0,
  "points": [
    { "time_days": 0.0, "concentration": 0.0, "dose_administered": 250.0 },
    { "time_days": 0.167, "concentration": 3.84, "dose_administered": null },
    ...
  ],
  "summary": {
    "peak_concentration": 42.15,
    "trough_concentration": 19.82,
    "average_concentration": 28.64,
    "accumulation_ratio": 2.05
  }
}
```

---

## Localization Support

Clients specify their preferred locale via the `Accept-Language` HTTP header:

```bash
# English (default)
curl -H "Accept-Language: en" http://localhost:8083/categories

# Portuguese
curl -H "Accept-Language: pt" http://localhost:8083/categories

# Spanish
curl -H "Accept-Language: es" http://localhost:8083/categories

# French
curl -H "Accept-Language: fr" http://localhost:8083/categories
```

Supported locales: `en`, `pt`, `es`, `fr`. Translatable fields (`name` on a
compound or formulation) accept a plain string, written in the request
language, `{"i18n_key": "pt", "translation": "…"}` to target a specific
locale without changing the request's `Accept-Language`, or a list of those
objects to write several locales in one request.

Add `?translations=all` to `GET /compounds` or `GET /formulations` to embed
every stored name in the listed items, so a sync script can translate only what
is missing:

```json
{
  "data": [
    {
      "id": 1,
      "slug": "testosterone",
      "name": "Testosterone",
      "translations": { "en": "Testosterone", "pt": "Testosterona" }
    }
  ]
}
```

A locale that is absent has not been translated yet.

---

## Running and Testing

### Build and Run
```bash
cargo build --release
cargo run
```

### Run Tests
```bash
cargo test
cargo clippy -- -D warnings
cargo fmt --check
```

---

## Docker & Deployment Setup

### Docker Compose
Run the API with persistent volume storage:
```bash
docker compose up -d --build
```
The server will be available on `http://localhost:8083`.

### Off-site Backups with Litestream
The `docker-compose.yml` includes an optional `litestream` backup profile configured for Tigris, Filebase, and Supabase Storage:
```bash
# Start with live replication
docker compose --profile backup up -d

# Restore from a backup target
docker compose stop api
docker compose --profile backup run --rm --no-deps litestream restore filebase
docker compose start api
```

### GitHub Actions Workflows
- [`.github/workflows/docker.yml`](file:///home/ego/Documents/swift-rp/pharma-db/.github/workflows/docker.yml): Multi-platform build matrix (`linux/amd64`, `linux/arm64` native, `linux/arm/v7` cross-compiled) pushing directly to GitHub Container Registry (`ghcr.io`) with registry caching and digest manifest merging.
- [`.github/workflows/ci.yml`](file:///home/ego/Documents/swift-rp/pharma-db/.github/workflows/ci.yml): Automated CI validating `cargo check`, `cargo test`, and `cargo clippy`.

