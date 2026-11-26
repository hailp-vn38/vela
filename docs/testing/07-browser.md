# Testing 07 — Browser module

## Opt-in integration tests

The browser integration binaries use a real obscura endpoint only when
`BROWSER_TEST_ENDPOINT` is set. Without it, each binary prints one line that the live check was not
run and passes, so ordinary package and workspace gates do not require Docker or a browser.

Start an obscura test instance that is reachable from the test process, then run:

```bash
BROWSER_TEST_ENDPOINT=http://127.0.0.1:9222 \
BROWSER_TEST_HTTP_HOST=host.docker.internal \
scripts/agent-test.sh targeted real_browser_endpoint_contract vela-server

BROWSER_TEST_ENDPOINT=http://127.0.0.1:9222 \
BROWSER_TEST_HTTP_HOST=host.docker.internal \
scripts/agent-test.sh targeted real_browser_site_auth_blocks_external_host vela-server
```

`BROWSER_TEST_ENDPOINT` is the HTTP CDP endpoint reachable by the test process. The crawl test puts
a TCP proxy between the runtime and that endpoint; it cuts and restores existing connections to
check recovery without restarting obscura. The proxy keeps obscura's expected `Host` port.

The test server binds to `0.0.0.0` on an ephemeral port. `BROWSER_TEST_HTTP_HOST` is the host name or
IP address that the obscura container can use to reach that server. Docker Desktop normally
provides `host.docker.internal`; on Linux, configure that name to the host gateway for the **test
container only**, or provide another address reachable from the browser container. The obscura test
instance must be allowed to request this test server. If private-network access is required, enable
`--allow-private-network` only on that isolated test instance; do not change the production browser
container policy.

The crawl binary checks static and JavaScript pages, redirects, 404 status, cookies and context
isolation, image blocking, capacity (`Busy`), and connection recovery. The SiteAuth binary checks a
direct disallowed navigation and a page-driven redirect to an unlisted host. Both fail when the
endpoint is configured but unavailable. Record the obscura version and any unsupported CDP
capability under the relevant issue's `## Comments`; capability limitations must agree with
`docs/chromium-browser-module-implementation-guide.md` section 14.6.

Run these opt-in binaries as a browser qualification gate when updating the obscura image or CDP
integration. Keep them separate from default CI/package gates, which do not have a live endpoint.

Automated no-endpoint gate:

```bash
scripts/agent-test.sh package vela-server
```

Keep that result separate from the opt-in obscura run; a package pass without the environment
variable does not establish real-browser acceptance.
