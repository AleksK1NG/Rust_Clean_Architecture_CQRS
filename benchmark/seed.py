"""Generate an ID file for k6 from the local Orders API. No database shortcuts."""

from concurrent.futures import ThreadPoolExecutor
import json
from pathlib import Path
import random
import sys
import time
from urllib.request import Request, urlopen
from uuid import uuid4

ORDERS = "http://127.0.0.1:18080/api/v1/orders"
CATALOG = Path(__file__).resolve().parents[1] / "deploy/mocks/products.json"
PRODUCTS = [product["id"] for product in json.loads(CATALOG.read_text()) if product["available"]]
CUSTOMERS = [str(uuid4()) for _ in range(500)]


def create_order(index):
    products = random.sample(PRODUCTS, 1 + index % 3)
    checkout = {
        "customer_id": CUSTOMERS[index % len(CUSTOMERS)],
        "sales_channel": "store",
        "fulfillment_method": "pickup",
        "recipient": {
            "first_name": "Demo",
            "last_name": "Customer",
            "phone": "+14155550142",
            "email": "demo@example.test",
        },
        "items": [{"product_id": product, "quantity": random.randint(1, 3)} for product in products],
    }

    request = Request(ORDERS, json.dumps(checkout).encode(), {"Content-Type": "application/json"})
    with urlopen(request, timeout=12) as response:
        return json.load(response)["id"]


def indexed():
    with urlopen(ORDERS + "/search/page?sales_channel=store&limit=1", timeout=12) as response:
        return json.load(response)["total"]


def main():
    # On a dedicated stack, resume only from committed, indexed store orders.
    existing = indexed()
    if existing > 10_000:
        raise ValueError("Use a fresh stack for the benchmark")

    order_ids = []
    for page in range(1, (existing + 99) // 100 + 1):
        with urlopen(f"{ORDERS}/search/page?sales_channel=store&limit=100&page={page}", timeout=12) as response:
            order_ids.extend(order["id"] for order in json.load(response)["orders"])

    if len(set(order_ids)) != existing:
        raise ValueError("Wait for a stable index before resuming")

    with ThreadPoolExecutor(max_workers=3) as workers:
        order_ids.extend(workers.map(create_order, range(existing, 10_000)))

    deadline = time.monotonic() + 300
    while indexed() < 10_000:
        if time.monotonic() >= deadline:
            raise TimeoutError("The search index did not catch up within five minutes")

        time.sleep(2)

    json.dump(order_ids, sys.stdout)


if __name__ == "__main__":
    main()
