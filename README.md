# SAR Tool

A high-performance **Software Architecture Reconstruction (SAR)** tool built in Rust.

SAR Tool provides a unified workflow for analyzing distributed architecture systems. It crawls project directories, dispatches files for extraction via `tree-sitter`, and synthesizes the data into structured JSON models (views).

---

## Disclaimer

First, this repository is currently anonymized. Second, `main` branch currently includes multi-pass SAR. Single-pass SAR is on the branch `single-pass`. Another version is the combination of multi-pass with LLM in order to achieve the most precise reconstruction. The combination is located on the branch `sage-rework`.

## Overview

SAR Tool reconstructs architectural views and persists them within a **Neo4j** graph database, mapping them to Git-based repository metadata to ensure strict version consistency.

### Key Capabilities:

- **Automated Extraction:** Uses `tree-sitter` for fast, precise code parsing.
- **Multi-View Synthesis:** Generates JSON models for different architectural perspectives.
- **Graph Storage:** Maps reconstructed views to repository metadata in Neo4j.
- **Distributed Ready:** Designed to handle complex, distributed architectural styles.

---

## Installation & Setup

### Prerequisites

- **Rust & Cargo** (Edition 2024) – [Install via rustup](https://rustup.rs/)
- **Docker & Docker Compose** – Required for database storage and full-stack deployment.

---

## Usage: Command Line Interface (CLI)

The CLI is the preferred lightweight method when you only need to generate SAR views as JSON files without a full database stack.

### 1. Clone the Repository

```bash
git clone https://github.com/katyadam/software-architecture-reconstruction-tool.git
cd software-architecture-reconstruction-tool
```

### 2. Basic Execution

```bash
cargo run -p cli --release -- \
  -p ./path/to/target-project \
  -c ./configuration.json \
  -f ./constants.json \
  -o ./output-directory
```

### Viewing the Service Graph

`agentic-cli` takes the same options. Next to its JSON files it writes `graph.html`, an interactive page of the service dependency graph:

```bash
cargo run -p agentic-cli --release -- \
  -p ./path/to/target-project \
  -c ./configuration.json \
  -o ./output-directory
```

Open `output-directory/graph.html` in a browser. It is one file and needs no network. Select a service to see its callers, or a dependency to see the calls and the evidence behind it; calls without a match are listed too. The page holds excerpts of the analysed source, so share it only with people who may read that source.

![Service graph with the evidence of one dependency](docs/images/graph-page.jpg)

### Example: Benchmarking "Train-Ticket"

To run the benchmark, the target project must be a **sibling directory** to SAR tool.

1. **Clone Train-Ticket:**

```bash
# In the parent directory where SAR tool is located
git clone https://github.com/FudanSELab/train-ticket
```

2. **Run Analysis:**

Existing service configs can additionally provide prepared Java build inputs for
call-graph enrichment and test-impact analysis. These fields are optional; see
[Java analysis inputs](docs/java-analysis-inputs.md) for the manifest format and
the standalone `test-impact --config-file` workflow.

```bash
# From within the software-architecture-reconstruction-tool directory
cargo run -p cli --release -- \
  -p ../train-ticket \
  -c ./config/configurations/local-train-ticket-config.json \
  -o ./output-directory
```

> **Note:** The output will be generated as JSON files in the specified `./output-directory`.

---

## LLM-Enhanced Resolution (Sage)

The `sage` crate provides an optional LLM fallback arbiter that resolves REST call sites the static passes could not determine — e.g. env-var-injected base URLs, builder chains, or reflective references.

Currently, it connects to a locally running [Ollama](https://ollama.com) instance via the OpenAI-compatible API.

### 1. Install Ollama

```bash
curl -fsSL https://ollama.com/install.sh | sh
```

Or download from [ollama.com](https://ollama.com).

### 2. Pull a Model

The recommended model is `qwen2.5-coder:7b` (good balance of speed and code reasoning):

```bash
ollama pull qwen2.5-coder:7b
```

Other supported options:

| Model               | Size  | Notes                   |
| ------------------- | ----- | ----------------------- |
| `qwen2.5-coder:7b`  | ~4 GB | Recommended             |
| `qwen2.5-coder:14b` | ~8 GB | Higher accuracy, slower |
| `codellama:7b`      | ~4 GB | Alternative             |

### 3. Start Ollama

```bash
ollama serve
```

Ollama listens on `http://localhost:11434` by default.

### 4. Run the Integration Tests

```bash
cargo test -p sage -- --ignored
```

This runs all `#[ignore]`-marked tests against a live Ollama instance and prints the resolved URL, confidence score, evidence, and reasoning for each query.

### Connecting Programmatically

```rust
use sage::client::{SageClient, SageQuery, QueryKind};

let client = SageClient::new(
    "http://localhost:11434/v1",  // Ollama base URL
    "qwen2.5-coder:7b",          // model name
    0.7,                         // minimum confidence threshold
);
```

### Running Evaluation with LLM over Empaia with Env-scraping

```bash
cargo run -p cli --release -- \
    -p /butler/empaia \
    -c ./config/configurations/local-empaia-config.json \
    -o ./output-empaia \
    --scrape \
    --llm
```

### Using a Hosted Provider (e.g. Groq)

Any OpenAI-compatible endpoint works. Set `LLM_API_KEY` (defaults to `ollama` when unset):

```bash
LLM_API_KEY=gsk_... cargo run -p cli --release -- \
    -p /butler/empaia \
    -c ./config/configurations/local-empaia-config.json \
    -o ./output-empaia \
    --scrape \
    --llm \
    --llm-url https://api.groq.com/openai/v1 \
    --llm-model openai/gpt-oss-120b
```

Responses below the confidence threshold or with no supporting evidence are rejected with a typed `SageError`. See `sage/src/response.rs` for the full error taxonomy.

### Jev Fact Acquisition (DDFA)

`--resolver` picks the backend for residuals the deterministic matcher misses
(with `--llm`): `matcher` (none), `sage` (LLM, default), `once` or `acquire`
(TypeSafe Jev, needs `--typesafe` and `TYPESAFE_API_KEY` in `.env`).
`acquire` lets Jev request facts (definitions, callers, constants, imported
files of the same language) until it can pick the target service.

```bash
cargo run -p cli --release -- \
    -p ../empaia \
    -c ./config/configurations/local-empaia-config.json \
    -f ./config/constants/empaia-constants.json \
    -o ./output-empaia \
    --scrape --llm --typesafe --resolver acquire
```

`--jev-match` (needs `--typesafe`) asks Jev to pick the endpoint of REST calls
the unifier leaves ambiguous, and of unmatched calls whose host names one
service. Candidates with probability >= `JEV_MATCH_MIN` (default `0.2`) are
kept and tagged `jev`; a `none` answer or an error keeps the static match.

Tuning: `DDFA_MAX_STEPS` (6), `DDFA_ENOUGH` (0.7), `DDFA_TARGET_MIN` (0.5),
`DDFA_ONCE_FACTS` (12). Each residual logs one `[ddfa]` row to stdout and `JEV_LOG`.

---

## Full-Stack Deployment

To access the full suite of features—including metadata storage and Neo4j visualization—use the Docker-based setups.

### Option A: Development Mode (Cargo + Docker)

_Best for testing full-stack capabilities with local code changes._

0. **Create .env**
   In synthesizer, extractor-runtime, manager and constant-scanner, create .env files from their respective .env.example files.

1. **Start Databases:**

```bash
# Start Neo4J (Architectural Views)
cd synthesizer && docker compose up -d && cd ..

# Start Postgres (Constants)
docker run -d --name constant-scanner-db -e POSTGRES_PASSWORD=password -e POSTGRES_USER=postgres -e POSTGRES_DB=constant-scanner-db -p 5433:5432 postgres

# Run diesel (ORM)
cd constant-scanner
cargo install diesel_cli --no-default-features --features postgres

## If you see 'rust-lld: error: unable to find library -lpq' error run:
dnf install postgresql-devel # or your OS equivalent

diesel setup
diesel migration run

cd ..

# Start Postgres (Metadata)
docker run -d --name manager-db -e POSTGRES_PASSWORD=password -e POSTGRES_USER=postgres -e POSTGRES_DB=manager-db -p 5432:5432 postgres

cd manager
diesel setup
diesel migration run
cd ..
```

2. **Launch Services:**

```bash
./run_info.sh
./run_client.sh
```

3. Create testing metadata:

- Navigate to: `http://localhost:8081/swagger-ui/#/`
- Create Project
- Create Codebase - pass created Project UUID
- Create Configuration - pass ./config/configurations/train-ticket-config.json, into the `configuration_data` field
- Create Commit - pass created Codebase UUID and Configuration UUID

4. **Upload Project:** Navigate to `http://localhost:3000/upload.html`, fill in the metadata, and upload the project folder.

---

### Option B: Production Mode (Full Docker Compose)

_Best for a stable, fully containerized environment._

```bash
# In the root directory
docker compose up -d
```

#### Service Map & Interfaces

Once running, you can access the following services:

| Service               | Endpoint         | Purpose                         |
| --------------------- | ---------------- | ------------------------------- |
| **Synthesizer**       | `localhost:8080` | View synthesis engine           |
| **Manager**           | `localhost:8081` | Project & Commit metadata       |
| **Extractor-Runtime** | `localhost:8082` | `tree-sitter` extraction worker |
| **Constant-Scanner**  | `localhost:8083` | Static constant analysis        |
| **Neo4j Interface**   | `localhost:7475` | Graph visualization & storage   |

**Neo4j Database Port Mapping:**

- **:7687** — Context Map DB
- **:7688** — SDG (System Dependency Graph) DB
- **:7689** — IMCG (Inter-Microservice Call Graph) DB
