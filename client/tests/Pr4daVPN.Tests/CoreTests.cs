using System.Net;
using System.Security.Cryptography;
using System.Text;
using Pr4daVPN.Core.Crypto;
using Pr4daVPN.Core.Models;
using Pr4daVPN.Core.Protocol;
using Xunit;

namespace Pr4daVPN.Tests;

public class CoreTests
{
    [Fact]
    public void HandshakeRequest_EncodeDecode_RoundTrip()
    {
        var original = new HandshakeRequest
        {
            Version = ProtocolConstants.Version,
            Key = "pr4da-live-testuser1234567890abcdef",
            ClientNonce = 1234567890123456789UL
        };

        byte[] encoded = original.Encode();
        var decoded = HandshakeRequest.Decode(encoded);

        Assert.Equal(original.Version, decoded.Version);
        Assert.Equal(original.Key, decoded.Key);
        Assert.Equal(original.ClientNonce, decoded.ClientNonce);
    }

    [Fact]
    public void TunnelCipher_EncryptDecrypt_RoundTrip()
    {
        string accessKey = "pr4da-master-testadmin1234567890abcdef";
        using var cipher = new TunnelCipher(accessKey);

        byte[] plaintext = Encoding.UTF8.GetBytes("Hello pr4daVPN secure tunnel payload!");
        byte[] ad = Encoding.UTF8.GetBytes("header-ad-v1");
        ulong seq = 42;

        byte[] ciphertext = new byte[plaintext.Length];
        byte[] tag = new byte[16];

        cipher.Encrypt(seq, plaintext, ad, ciphertext, tag);

        byte[] decrypted = new byte[plaintext.Length];
        cipher.Decrypt(seq, ciphertext, tag, ad, decrypted);

        Assert.Equal(plaintext, decrypted);
    }

    [Fact]
    public void TunnelCipher_TamperedCiphertext_ThrowsCryptographicException()
    {
        string accessKey = "pr4da-live-test12345";
        using var cipher = new TunnelCipher(accessKey);

        byte[] plaintext = Encoding.UTF8.GetBytes("Sample confidential game packet");
        byte[] ad = [0x01, 0x02];
        ulong seq = 100;

        byte[] ciphertext = new byte[plaintext.Length];
        byte[] tag = new byte[16];
        cipher.Encrypt(seq, plaintext, ad, ciphertext, tag);

        // Tamper with tag
        tag[0] ^= 0xFF;

        byte[] decrypted = new byte[plaintext.Length];
        Assert.Throws<AuthenticationTagMismatchException>(() =>
        {
            cipher.Decrypt(seq, ciphertext, tag, ad, decrypted);
        });
    }

    [Fact]
    public void ClientConfig_Defaults_Valid()
    {
        var config = new ClientConfig();
        Assert.Equal("138.2.78.202:51820", config.ServerEndpoint);
        Assert.Equal(TunnelMode.FullTunnel, config.Mode);
        Assert.NotEmpty(config.CustomApps);
    }
}
