-- App-emulation baseline schema (HTTP / Neon / drivers).
DROP TABLE IF EXISTS app_emul_orders;
DROP TABLE IF EXISTS app_emul_products;

CREATE TABLE app_emul_products (
  id serial PRIMARY KEY,
  sku text NOT NULL UNIQUE,
  name text NOT NULL,
  price_cents int NOT NULL
);

CREATE TABLE app_emul_orders (
  id serial PRIMARY KEY,
  product_id int NOT NULL REFERENCES app_emul_products(id),
  qty int NOT NULL,
  created_at timestamptz NOT NULL DEFAULT now()
);
