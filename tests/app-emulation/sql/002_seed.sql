INSERT INTO app_emul_products (sku, name, price_cents) VALUES
  ('SKU-1', 'Widget', 999),
  ('SKU-2', 'Gadget', 1499);

INSERT INTO app_emul_orders (product_id, qty)
SELECT id, 2 FROM app_emul_products WHERE sku = 'SKU-1';
