"""Local catalog and billing fixtures, served as independent HTTP processes."""

import argparse
from contextlib import closing
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
import socket
import sqlite3
from uuid import UUID


PRODUCTS = {item["id"]: item for item in json.loads(
    Path(__file__).with_name("products.json").read_text()
)}


IMAGE_ROOT = Path(__file__).with_name("images")
IMAGES = {f"/images/{image.name}": image for image in IMAGE_ROOT.glob("*.svg")}
PUBLIC_URL = os.getenv("CATALOG_PUBLIC_URL", "http://127.0.0.1:18090").rstrip("/")
for product in PRODUCTS.values():
    product["image_urls"] = [
        f"{PUBLIC_URL}/images/{url.rsplit('/', 1)[-1]}" for url in product["image_urls"]
    ]


def billing_connection(path):
    return sqlite3.connect(path, timeout=5, isolation_level=None)


def setup_billing(path):
    with closing(billing_connection(path)) as db:
        db.executescript("""
            CREATE TABLE IF NOT EXISTS operations (
                id TEXT PRIMARY KEY, request TEXT NOT NULL, status TEXT NOT NULL
            );
            CREATE TABLE IF NOT EXISTS scenarios (
                order_id TEXT NOT NULL, kind TEXT NOT NULL, status TEXT NOT NULL,
                disconnect INTEGER NOT NULL, PRIMARY KEY (order_id, kind)
            );
        """)


class MockHandler(BaseHTTPRequestHandler):
    def reply(self, status, body):
        data = json.dumps(body).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def json_body(self):
        length = int(self.headers["Content-Length"])
        if not 0 < length <= 16384:
            raise ValueError("invalid body length")
        return json.loads(self.rfile.read(length))

    def do_GET(self):
        if self.server.mode == "catalog" and self.path in IMAGES:
            image = IMAGES[self.path].read_bytes()

            self.send_response(200)
            self.send_header("Content-Type", "image/svg+xml")
            self.send_header("Content-Length", str(len(image)))
            self.end_headers()
            self.wfile.write(image)

            return

        if self.path == "/health":
            self.reply(200, {"status": "ok"})
            return
        parts = self.path.split("/")
        if self.server.mode != "billing" or len(parts) != 3 or parts[1] != "operations":
            self.reply(404, {"error": "unknown path"})
            return
        try:
            operation_id = str(UUID(parts[2]))
        except ValueError:
            self.reply(400, {"error": "invalid operation ID"})
            return
        with closing(billing_connection(self.server.database)) as db:
            row = db.execute("SELECT status FROM operations WHERE id = ?", (operation_id,)).fetchone()
        if row is None:
            self.reply(404, {"error": "operation missing"})
        else:
            self.reply(200, {"status": row[0]})

    def do_POST(self):
        if self.server.mode != "catalog" or self.path != "/products/lookup":
            self.reply(404, {"error": "unknown path"})
            return
        try:
            product_ids = self.json_body()["product_ids"]
            if not isinstance(product_ids, list):
                raise ValueError("expected product ID list")
            product_ids = [str(UUID(product_id)) for product_id in product_ids]
        except (ValueError, KeyError, TypeError, AttributeError):
            self.reply(400, {"error": "invalid lookup"})
            return
        self.reply(200, [PRODUCTS[product_id] for product_id in product_ids if product_id in PRODUCTS])

    def do_PUT(self):
        if self.server.mode != "billing":
            self.reply(404, {"error": "unknown path"})
            return
        parts = self.path.split("/")
        try:
            if len(parts) == 3 and parts[1] == "operations":
                self.put_operation(str(UUID(parts[2])), self.json_body())
            elif len(parts) == 4 and parts[1] == "scenarios":
                self.put_scenario(str(UUID(parts[2])), parts[3], self.json_body())
            else:
                self.reply(404, {"error": "unknown path"})
        except (ValueError, KeyError, TypeError, AttributeError):
            self.reply(400, {"error": "invalid billing request"})
        except sqlite3.Error:
            self.reply(503, {"error": "billing state unavailable"})

    def put_scenario(self, order_id, kind, scenario):
        status, disconnect = scenario.get("status", "succeeded"), scenario.get("disconnect", False)
        if kind not in ("payment", "refund") or status not in ("succeeded", "declined") or type(disconnect) is not bool:
            raise ValueError("invalid scenario")
        with closing(billing_connection(self.server.database)) as db:
            db.execute("INSERT OR REPLACE INTO scenarios VALUES (?, ?, ?, ?)", (order_id, kind, status, int(disconnect)))
        self.reply(200, {"status": status, "disconnect": disconnect})

    def put_operation(self, operation_id, operation):
        kind = operation["kind"]
        order_id = str(UUID(operation["order_id"]))
        payment_id = operation.get("payment_id")
        if kind not in ("payment", "refund") or type(operation["amount"]) is not int or operation["amount"] < 0:
            raise ValueError("invalid kind or amount")
        if operation["currency"] != "USD" or (kind == "refund") != (payment_id is not None):
            raise ValueError("invalid payment reference or currency")
        encoded = json.dumps(operation, sort_keys=True)
        disconnect = False
        with closing(billing_connection(self.server.database)) as db:
            db.execute("BEGIN IMMEDIATE")
            row = db.execute("SELECT request, status FROM operations WHERE id = ?", (operation_id,)).fetchone()
            if row:
                if row[0] != encoded:
                    self.reply(409, {"error": "operation ID already used"})
                    return
                status = row[1]
            else:
                scenario = db.execute("SELECT status, disconnect FROM scenarios WHERE order_id = ? AND kind = ?", (order_id, kind)).fetchone()
                status, disconnect = scenario or ("succeeded", False)
                if kind == "refund":
                    original = db.execute("SELECT request, status FROM operations WHERE id = ?", (str(UUID(payment_id)),)).fetchone()
                    if not self.valid_refund(original, operation):
                        status = "declined"
                db.execute("INSERT INTO operations VALUES (?, ?, ?)", (operation_id, encoded, status))
            db.commit()

        if disconnect:
            self.log_message("PUT /operations/%s operation saved, simulating a lost response", operation_id)
            self.close_connection = True
            self.connection.shutdown(socket.SHUT_WR)
            return

        self.reply(200, {"status": status})

    @staticmethod
    def valid_refund(original, refund):
        if original is None or original[1] != "succeeded":
            return False
        payment = json.loads(original[0])
        return payment["kind"] == "payment" and all(
            payment[key] == refund[key] for key in ("order_id", "amount", "currency")
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("billing", "catalog"))
    parser.add_argument("--port", type=int, default=8080)
    parser.add_argument("--database", default="/data/billing.sqlite")
    args = parser.parse_args()
    if args.mode == "billing":
        setup_billing(args.database)
    server = ThreadingHTTPServer(("0.0.0.0", args.port), MockHandler)
    server.mode = args.mode
    server.database = args.database
    server.serve_forever()
