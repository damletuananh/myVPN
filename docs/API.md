# pr4daVPN Admin REST API Specification 📡

The **pr4daVPN Relay Server** exposes a secure REST API on TCP port `51821` specifically to serve the in-app Admin Management Dashboard.

---

## 1. Authentication & Authorization

All management endpoints require an **Admin Master Key** passed in the HTTP Authorization header:

```http
Authorization: Bearer pr4da-master-xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx
Content-Type: application/json
```

- **Valid Admin Key:** `200 OK` with JSON response payload.
- **Missing Token:** `401 Unauthorized` (`{"error": "missing authorization header"}`).
- **Invalid / Regular User Key:** `403 Forbidden` (`{"error": "admin privileges required"}`).

---

## 2. API Endpoints

### 2.1 Get System Telemetry
- **Method:** `GET`
- **Path:** `/api/v1/status`
- **Description:** Returns server uptime, memory usage, connected tunnel clients, and aggregate throughput.

#### Response Example (`200 OK`):
```json
{
  "version": "1.0.0",
  "status": "running",
  "uptimeSeconds": 86400,
  "listenPort": 51820,
  "tunDevice": "pr4da0",
  "activeSessions": 2,
  "totalRxBytes": 15482910,
  "totalTxBytes": 19284102
}
```

---

### 2.2 List All Access Keys
- **Method:** `GET`
- **Path:** `/api/v1/admin/keys`
- **Description:** Retrieves all generated access keys along with usage metrics and active status.

#### Response Example (`200 OK`):
```json
[
  {
    "id": "key-01",
    "name": "Hoang_Valorant",
    "role": "user",
    "key": "pr4da-live-a1b2c3d4e5f67890abcdef1234567890",
    "status": "active",
    "createdAt": "2026-09-13T03:30:00Z",
    "lastSeenAt": "2026-09-13T03:40:12Z",
    "bytesUsed": 440401920,
    "isOnline": true
  },
  {
    "id": "key-02",
    "name": "Nam_Roblox",
    "role": "user",
    "key": "pr4da-live-99a8b7c6d5e4f3a2b1c0d9e8f7a6b5c4",
    "status": "revoked",
    "createdAt": "2026-09-12T18:20:00Z",
    "lastSeenAt": "2026-09-12T20:00:00Z",
    "bytesUsed": 12582912,
    "isOnline": false
  }
]
```

---

### 2.3 Create New Access Key
- **Method:** `POST`
- **Path:** `/api/v1/admin/keys`
- **Description:** Generates a new cryptographically secure access key for a friend or device.

#### Request Body:
```json
{
  "name": "Tuan_PUBG",
  "note": "Gift key for Tuan"
}
```

#### Response Example (`201 Created`):
```json
{
  "id": "key-03",
  "name": "Tuan_PUBG",
  "role": "user",
  "key": "pr4da-live-77c8d9e0f1a2b3c4d5e6f7a8b9c0d1e2",
  "status": "active",
  "createdAt": "2026-09-13T03:45:00Z",
  "bytesUsed": 0,
  "isOnline": false
}
```

---

### 2.4 Toggle Key Status (Revoke / Enable)
- **Method:** `PUT`
- **Path:** `/api/v1/admin/keys/{id}/toggle`
- **Description:** Instantly revokes or re-enables a key. If revoked, active sessions under this key are forcibly terminated immediately.

#### Response Example (`200 OK`):
```json
{
  "id": "key-01",
  "name": "Hoang_Valorant",
  "status": "revoked",
  "updatedAt": "2026-09-13T03:46:00Z"
}
```

---

### 2.5 Delete Access Key
- **Method:** `DELETE`
- **Path:** `/api/v1/admin/keys/{id}`
- **Description:** Permanently deletes an access key from the server registry.

#### Response Example (`200 OK`):
```json
{
  "success": true,
  "message": "Key key-01 permanently deleted"
}
```
