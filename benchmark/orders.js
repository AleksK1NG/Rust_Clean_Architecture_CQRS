import http from 'k6/http';
import { SharedArray } from 'k6/data';
import { Counter } from 'k6/metrics';

const orders = 'http://127.0.0.1:18080/api/v1/orders';
const peak = Number(__ENV.PEAK_RPS || 3000);
const ids = new SharedArray('seed orders', () => JSON.parse(open(__ENV.ORDER_IDS)));
const products = new SharedArray('products', () =>
    JSON.parse(open('../deploy/mocks/products.json')).filter(product => product.available).map(product => product.id)
);

if (ids.length !== 10000 || !Number.isInteger(peak) || peak < 100 || peak > 3000 || peak % 10 !== 0) {
    throw new Error('Provide 10,000 seeded IDs and a peak of 100–3000 RPS in steps of 10');
}

const created = new Counter('orders_created');
const profiles = { detail: 60, cursor: 20, page: 10, create: 10 };
const scenarios = {};
const thresholds = {
    http_req_failed: [{ threshold: 'rate<0.05', abortOnFail: true, delayAbortEval: '10s' }],
};

for (const [endpoint, share] of Object.entries(profiles)) {
    const target = peak * share / 100;
    const warm = Math.min(1000, peak) * share / 100;

    scenarios[endpoint] = {
        executor: 'ramping-arrival-rate',
        exec: endpoint,
        startRate: share,
        timeUnit: '1s',
        gracefulStop: '0s',
        preAllocatedVUs: Math.ceil(target * 0.06),
        maxVUs: Math.ceil(target * 0.2),
        stages: [
            { duration: '5s', target: share },
            { duration: '5s', target: warm },
            { duration: '10s', target },
            { duration: '35s', target },
            { duration: '5s', target: 0 },
        ],
    };

    // Ask k6 for endpoint submetrics in the exported summary.
    thresholds['http_req_duration{scenario:' + endpoint + '}'] = ['p(95)>=0'];
    thresholds['http_reqs{scenario:' + endpoint + '}'] = ['count>0'];
}

export const options = {
    scenarios,
    thresholds,
    discardResponseBodies: true,
    summaryTrendStats: ['avg', 'med', 'p(95)', 'p(99)', 'max'],
    systemTags: ['status', 'method', 'name', 'scenario', 'expected_response', 'error_code'],
};

function pick(values) {
    return values[Math.floor(Math.random() * values.length)];
}

const getOptions = {
    timeout: '10s',
    responseCallback: http.expectedStatuses(200),
};

export function detail() {
    http.get(orders + '/' + pick(ids), { ...getOptions, tags: { name: 'GET order' } });
}

export function cursor() {
    const filter = pick(['query=MacBook', 'query=wireless', 'query=GeForce', 'query=iPhone', 'query=display']);
    const sort = pick(['created_at', 'updated_at']);

    http.get(orders + '/search?' + filter + '&limit=5&sort_by=' + sort, {
        ...getOptions,
        tags: { name: 'GET cursor' },
    });
}

export function page() {
    const filter = pick(['brand=Apple', 'category=Laptops', 'brand=NVIDIA', 'min_unit_price=100.00&max_unit_price=800.00']);
    const number = 1 + Math.floor(Math.random() * 10);

    http.get(orders + '/search/page?' + filter + '&limit=5&page=' + number, {
        ...getOptions,
        tags: { name: 'GET page' },
    });
}

export function create() {
    const checkout = {
        customer_id: '20000000-0000-4000-8000-' + String(1 + Math.floor(Math.random() * 500)).padStart(12, '0'),
        sales_channel: 'mobile',
        fulfillment_method: 'pickup',
        recipient: { first_name: 'Demo', last_name: 'Shopper', email: 'shopper@example.test', phone: '+14155550142' },
        items: [{ product_id: pick(products), quantity: 1 + Math.floor(Math.random() * 3) }],
    };

    const response = http.post(orders, JSON.stringify(checkout), {
        headers: { 'Content-Type': 'application/json' },
        tags: { name: 'POST order' },
        responseCallback: http.expectedStatuses(201),
        timeout: '10s',
    });

    created.add(response.status === 201 ? 1 : 0);
}
