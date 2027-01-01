# 0009. One route for every request

- **Status:** accepted
- **Date:** 2026-12-29

## Why a decision is needed

Whoever sets a proxy does it so that nobody sees where a request comes from. One request that goes past it can undo that: a DNS question, a retry, or a fallback when the proxy is down.

## Decision

- The way out is one record, `Route`: a proxy (`http`, `https`, `socks5`) and an address for DNS over HTTPS. It is kept in the source library and set as a whole with `network.set`.
- One adapter makes all HTTP and DNS requests and takes the route for each of them. There is no second way out.
- **It fails closed.** If the proxy does not answer, or the saved route cannot be read at start, requests stop with "could not check". They never go out directly.
- The proxy looks up the names. `socks5` is treated as `socks5h`, because otherwise this computer would ask for them in the open.
- DNS sources cannot ask name servers through a proxy. They use DNS over HTTPS if an address is set, and otherwise do not run. Name servers named in a source are not used then.
- The proxy of the system is ignored, and the settings page is the only place to set one.
- A proxy address with a password is refused, because it would be kept in plain text.

## Options considered

- **Following the proxy of the system:** convenient, but it can change without anyone noticing, and it covers different programs differently.
- **Going out directly if the proxy is down:** more results, and the one thing a user of a proxy must be able to rule out.
- **A built-in DNS over HTTPS server:** works at once, but we would choose who sees every name.

## Evidence

`crates/platform/tests/web.rs` runs real requests against small local proxies: the proxy gets the name and not the address, nothing arrives directly when it is down, and DNS goes through it.

## Consequences

- **Behind a proxy we cannot see where a name leads.** Addresses such as `192.168.0.1` and names such as `localhost`, `nas.lan` or `router` still need approval. A public name that points into the network of the proxy does not. This matters most for a proxy on your own computer that connects from there.
- Requests that are already on their way when the route changes finish the old way.
- Pages that open in the browser do not use the route. The settings say so.
- Proxies that need a password do not work yet. They would need the keychain.
