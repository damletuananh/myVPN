using System.Buffers.Binary;
using System.Security.Cryptography;
using System.Text;

namespace Pr4daVPN.Core.Crypto;

public sealed class TunnelCipher : IDisposable
{
    private static readonly byte[] HkdfSalt = Encoding.UTF8.GetBytes("pr4daVPN-hkdf-salt-v1");
    private static readonly byte[] HkdfInfo = Encoding.UTF8.GetBytes("pr4daVPN-tunnel-cipher");

    private readonly ChaCha20Poly1305 _aead;
    private bool _disposed;

    public TunnelCipher(string accessKey)
    {
        if (string.IsNullOrWhiteSpace(accessKey))
            throw new ArgumentException("Access key cannot be empty", nameof(accessKey));

        if (!ChaCha20Poly1305.IsSupported)
            throw new PlatformNotSupportedException("ChaCha20-Poly1305 is not supported on this platform.");

        byte[] ikm = Encoding.UTF8.GetBytes(accessKey);
        byte[] derivedKey = HKDF.DeriveKey(HashAlgorithmName.SHA256, ikm, 32, HkdfSalt, HkdfInfo);

        _aead = new ChaCha20Poly1305(derivedKey);
        CryptographicOperations.ZeroMemory(derivedKey);
        CryptographicOperations.ZeroMemory(ikm);
    }

    public static void DeriveNonce(ulong seq, Span<byte> nonce)
    {
        if (nonce.Length < 12) throw new ArgumentException("Nonce span must be at least 12 bytes", nameof(nonce));
        nonce[..4].Clear();
        BinaryPrimitives.WriteUInt64BigEndian(nonce.Slice(4, 8), seq);
    }

    public void Encrypt(ulong seq, ReadOnlySpan<byte> plaintext, ReadOnlySpan<byte> ad, Span<byte> ciphertext, Span<byte> tag)
    {
        Span<byte> nonce = stackalloc byte[12];
        DeriveNonce(seq, nonce);
        _aead.Encrypt(nonce, plaintext, ciphertext, tag, ad);
    }

    public void Decrypt(ulong seq, ReadOnlySpan<byte> ciphertext, ReadOnlySpan<byte> tag, ReadOnlySpan<byte> ad, Span<byte> plaintext)
    {
        Span<byte> nonce = stackalloc byte[12];
        DeriveNonce(seq, nonce);
        _aead.Decrypt(nonce, ciphertext, tag, plaintext, ad);
    }

    public void Dispose()
    {
        if (!_disposed)
        {
            _aead.Dispose();
            _disposed = true;
        }
    }
}
