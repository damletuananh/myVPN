# simpleVPN Admin REST API Reference

The **simpleVPN Relay Server** (`simplevpn-relay`) exposes a REST API on TCP port `51821` (accessible over localhost or the VPN tunnel interface).

---

## 1. Authentication

Admin management endpoints require a valid admin key in the `Authorization` header:

```http
Authorization: Bearer <admin-master-key>
Content-Type: application/json
```

- Missing or invalid token: `401 Unauthorized`
- Non-admin user key: `403 Forbidden`

---

## 2. Endpoints

- `GET /api/v1/status` — Public relay health, uptime, listen port, TUN device, active session count, total RX/TX bytes.
- `GET` / `POST /api/v1/auth/verify` — Verifies whether an access key (passed via `Authorization: Bearer <key>` or JSON `{ "key": "..." }`) is active and whether it holds admin privileges (never echoes the raw key back).
- `GET /api/v1/admin/keys` (alias `/api/v1/keys`) — Lists all stored keys with online status and byte counters.
- `POST /api/v1/admin/keys` (alias `/api/v1/keys`) — Creates a new user key (`{ "name": "...", "description": "...", "role": "user", "expiresInDays": 30 }`).
- `PUT /api/v1/admin/keys/{id}/toggle` (and `/api/v1/admin/keys/{id}`, `/api/v1/keys/{id}/toggle`, `/api/v1/keys/{id}`) — Revokes or re-enables a non-admin key and immediately disconnects active sessions if revoked.
- `DELETE /api/v1/admin/keys/{id}` (alias `/api/v1/keys/{id}`) — Permanently removes a non-admin key and disconnects active sessions.
