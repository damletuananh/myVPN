using System.Buffers.Binary;
using System.Net;
using System.Text;

namespace Pr4daVPN.Core.Protocol;

public static class ProtocolConstants
{
    public const byte Version = 1;
    public static readonly byte[] MagicBytes = Encoding.ASCII.GetBytes("PR4D");

    public const byte PacketTypeData = 0x01;
    public const byte PacketTypeHandshakeReq = 0x02;
    public const byte PacketTypeHandshakeResp = 0x03;
    public const byte PacketTypeHeartbeat = 0x04;
    public const byte PacketTypeDisconnect = 0x05;

    public const byte StatusSuccess = 0x00;
    public const byte StatusInvalidKey = 0x01;
    public const byte StatusRevokedKey = 0x02;
    public const byte StatusServerFull = 0x03;
    public const byte StatusInternalErr = 0x04;

    public const int DataHeaderLen = 11; // 1 byte Type + 2 bytes SessionID + 8 bytes Seq
    public const int AuthTagLen = 16;   // Poly1305 Tag Length
}

public sealed class HandshakeRequest
{
    public byte Version { get; set; } = ProtocolConstants.Version;
    public required string Key { get; set; }
    public ulong ClientNonce { get; set; }

    public byte[] Encode()
    {
        byte[] keyBytes = Encoding.UTF8.GetBytes(Key);
        byte[] buffer = new byte[4 + 1 + 2 + keyBytes.Length + 8];

        ProtocolConstants.MagicBytes.CopyTo(buffer.AsSpan(0, 4));
        buffer[4] = Version;
        BinaryPrimitives.WriteUInt16BigEndian(buffer.AsSpan(5, 2), (ushort)keyBytes.Length);
        keyBytes.CopyTo(buffer.AsSpan(7, keyBytes.Length));
        BinaryPrimitives.WriteUInt64BigEndian(buffer.AsSpan(7 + keyBytes.Length, 8), ClientNonce);

        return buffer;
    }

    public static HandshakeRequest Decode(ReadOnlySpan<byte> buffer)
    {
        if (buffer.Length < 15) throw new FormatException("Handshake packet too short");
        if (!buffer[..4].SequenceEqual(ProtocolConstants.MagicBytes))
            throw new FormatException("Invalid protocol magic");

        byte ver = buffer[4];
        ushort keyLen = BinaryPrimitives.ReadUInt16BigEndian(buffer.Slice(5, 2));
        if (buffer.Length < 7 + keyLen + 8) throw new FormatException("Malformed key or nonce length");

        string key = Encoding.UTF8.GetString(buffer.Slice(7, keyLen));
        ulong nonce = BinaryPrimitives.ReadUInt64BigEndian(buffer.Slice(7 + keyLen, 8));

        return new HandshakeRequest
        {
            Version = ver,
            Key = key,
            ClientNonce = nonce
        };
    }
}

public sealed class HandshakeResponse
{
    public byte Status { get; set; }
    public ushort SessionID { get; set; }
    public required IPAddress AssignedIP { get; set; }
    public required IPAddress SubnetMask { get; set; }
    public ulong ServerNonce { get; set; }

    public static HandshakeResponse Decode(ReadOnlySpan<byte> buffer)
    {
        if (buffer.Length < 24) throw new FormatException("Handshake response too short");
        if (!buffer[..4].SequenceEqual(ProtocolConstants.MagicBytes) || buffer[4] != ProtocolConstants.PacketTypeHandshakeResp)
            throw new FormatException("Invalid handshake response magic/type");

        byte status = buffer[5];
        ushort sessId = BinaryPrimitives.ReadUInt16BigEndian(buffer.Slice(6, 2));
        IPAddress assignedIp = new IPAddress(buffer.Slice(8, 4).ToArray());
        IPAddress subnetMask = new IPAddress(buffer.Slice(12, 4).ToArray());
        ulong nonce = BinaryPrimitives.ReadUInt64BigEndian(buffer.Slice(16, 8));

        return new HandshakeResponse
        {
            Status = status,
            SessionID = sessId,
            AssignedIP = assignedIp,
            SubnetMask = subnetMask,
            ServerNonce = nonce
        };
    }
}
