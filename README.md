TRAVAIL FAIT PAR CLOVIS HUGOT ING3 IA

# Task Service API (Rust + Axum + SQLite)

Service REST autonome de gestion de tâches développé en Rust avec **Axum**, **SQLite (`sqlx`)**, validation et erreurs uniformes selon la **RFC 9457 (`application/problem+json`)**, et documentation **OpenAPI / Swagger UI (`utoipa`)**.

## Prérequis

- Rust et Cargo (`rustup` / `cargo`)
- `curl` (pour les tests en ligne de commande)

## Configuration

Le service se configure via des variables d'environnement (avec valeurs par défaut) :

| Variable | Description | Valeur par défaut |
| :--- | :--- | :--- |
| `PORT` | Port d'écoute HTTP du serveur | `8000` |
| `DATABASE_URL` | URL de connexion SQLite | `sqlite://tasks.db?mode=rwc` |

## Démarrage

```bash
# Démarrage avec la configuration par défaut (port 8000, base tasks.db)
cargo run

# Ou avec une configuration personnalisée
PORT=8081 DATABASE_URL="sqlite://dev.db?mode=rwc" cargo run