# B143 借来的加密层

原题两种位数都从 58/86 到 86/86。新题的 961 行在底座上两边相同，Windows 还没答。DESX 等缺口见末节。

依据 [CNG 算法名](https://learn.microsoft.com/windows/win32/seccng/cng-algorithm-identifiers)、[属性](https://learn.microsoft.com/windows/win32/seccng/cng-property-identifiers)、[伪句柄](https://learn.microsoft.com/windows/win32/seccng/cng-algorithm-pseudo-handles)和 [Server 2025 的答案](../../tools/nt-answers/crypt/windows-2025.tsv)。下表先记改前。只看过接口的地方不算程序跑通。

## 谁会用到

| 依据 | 接口或能力 | 改前的缺口 |
|---|---|---|
| [.NET 公开支持表](https://learn.microsoft.com/dotnet/standard/security/cross-platform-cryptography)，从托管接口推，没看源码 | SHA3、HMAC、Shake、Kmac、AesGcm、AesCcm、ChaCha20Poly1305、RSA、ECDsa、ECDiffieHellman、CngKey、X509Certificate2、ProtectedData | 候选入口见下表。CngKey 还涉及 NCryptOpenStorageProvider、OpenKey、GetProperty、ImportKey、ExportKey、FreeObject。TLS 还要 Schannel、证书链，原题不测 HTTPS |
| [OpenSSL 3 的 stunnel CNG provider](https://www.stunnel.org/cng-provider.html)，只核到公开说明 | 证书库查找、KSP 私钥签名、验签。候选接口 CertOpenStore、CertFindCertificateInStore、CryptAcquireCertificatePrivateKey、NCryptOpenKey、NCryptSignHash、NCryptVerifySignature | NCryptOpenKey 是桩。未核到这个 provider 的实现，调用表待补 |
| [OpenSSL 自带的 Windows 证书库](https://github.com/openssl/openssl/blob/master/providers/implementations/storemgmt/winstore_store.c) | CertOpenSystemStoreW、CertFindCertificateInStore、CertFreeCertificateContext、CertCloseStore | 有入口。这里取证书，不能由此判断 KSP 签名能用 |
| [libssh2 WinCNG](https://github.com/libssh2/libssh2/blob/master/src/wincng.c) | BCryptOpenAlgorithmProvider、CloseAlgorithmProvider、GenRandom、GetProperty、SetProperty、CreateHash、HashData、FinishHash、DestroyHash、GenerateKeyPair、FinalizeKeyPair、ImportKeyPair、ExportKey、Encrypt、Decrypt、SignHash、VerifySignature、SecretAgreement、DeriveKey、DestroySecret、DestroyKey，CryptDecodeObjectEx。RNG、MD5、SHA1/256/384/512、HMAC、RSA、DSA、DH、ECDH/ECDSA P256/384/521、AES CBC/ECB、3DES CBC、RC4 N/A，ObjectLength、HashDigestLength、ChainingMode、MessageBlockLength、TRUNCATE、PKCS1、PAD_NONE | 无填充 RSA 不支持，RC4 加密失败，CFB 反馈长度不可设 |
| [curl Schannel](https://github.com/curl/curl/blob/master/lib/vtls/schannel.c)、[验链](https://github.com/curl/curl/blob/master/lib/vtls/schannel_verify.c) | CertOpenStore、CertFindCertificateInStore、CertCloseStore、CertEnumCertificatesInStore、PFXImportCertStore、CryptStringToBinary、CryptQueryObject、CertAddCertificateContextToStore、CertFreeCertificateContext、CertGetNameString、CertFindExtension、CryptDecodeObjectEx、CertCreateCertificateChainEngine、CertGetCertificateChain、CertFreeCertificateChain、CertFreeCertificateChainEngine | 有入口，未测证书链、策略和 TLS |
| [libgit2 Schannel](https://github.com/libgit2/libgit2/blob/main/src/libgit2/streams/schannel.c) | CertGetCertificateChain、CertVerifyCertificateChainPolicy、CertFreeCertificateChain、CertFreeCertificateContext | 有入口，未测。未核到独立散列后端 |

## 接口按族查

表中省去 BCrypt 前缀。C0000002 是没实现，C00000BB 是不支持，C000000D 是参数不对。

| 接口 | 算法、属性、模式和填充 | 改前 |
|---|---|---|
| OpenAlgorithmProvider、GetProperty、SetProperty、CloseAlgorithmProvider | AlgorithmName、ObjectLength、HashDigestLength、HashBlockLength、KeyLengths、BlockLength、AuthTagLength、ChainingMode、PaddingSchemes、PrimitiveType | 前三种按内置表，AES/3DES 有块长和密钥范围，GCM 标签 12～16，RSA 填充只报 PKCS1 签名和 OAEP，没通用 HashBlockLength 和 PrimitiveType |
| EnumAlgorithms、EnumProviders、GetFipsAlgorithmMode、GenRandom | 伪句柄见题 | 枚举内置表，提供程序是桩，FIPS 不代表通过认证 |
| CreateHash、HashData、DuplicateHash、FinishHash、DestroyHash、Hash | MD2/4/5、SHA1/256/384/512 与 HMAC | 原题 14 行对。SHA3-256/384/512、SHAKE128/256、CSHAKE128/256、KMAC128/256、AES-CMAC、AES-GMAC 打不开 |
| GenerateSymmetricKey、DuplicateKey、Encrypt、Decrypt、ImportKey、ExportKey | AES CBC/ECB/CFB8/GCM、BLOCK_PADDING、Rfc3565KeyWrapBlob | 原题 CBC、CFB8、GCM 对。ECB 给 IV 答错参数，合真机。链式 GCM、CCM、XTS-AES、CHACHA20_POLY1305 缺 |
| 同上 | 3DES、3DES_112、DES、DESX、RC2 EffectiveKeyLength、RC4 | 3DES CBC 对，ECB 设模式失败。RC4 打得开算不了，其余打不开 |
| GenerateKeyPair、FinalizeKeyPair、SignHash、VerifySignature、Encrypt、Decrypt、ImportKeyPair、ExportKey、DestroyKey | RSA PKCS1、PSS、OAEP，RSA1/2/3，DSA、ECDSA | 原题签名对，PSS 后 PKCS1 加密 C00000E5，空标签 OAEP 加密 C000000D |
| SecretAgreement、DeriveKey、DestroySecret | DH、ECDH、ECCCurveName、HASH、HMAC、TLS_PRF、TRUNCATE | P-256/384/521 默认 HASH 长度对，有 RAW，没 HMAC、TLS PRF、curve25519 |
| DeriveKeyPBKDF2、KeyDerivation | PBKDF2、HKDF、SP800_108_CTR_HMAC | 直接 PBKDF2 对，后两种打不开 |
| NCryptOpenStorageProvider、CreatePersistedKey、FinalizeKey、GetProperty、SetProperty、ImportKey、ExportKey、Encrypt、Decrypt、FreeObject | RSA、PKCS8_PRIVATEKEY | 支持部分 RSA blob，Decrypt 是桩，OAEP 和 PKCS8 缺 |
| CryptProtectData、CryptUnprotectData、CryptProtectMemory、CryptUnprotectMemory，CryptAcquireContext、CryptDeriveKey、CryptGenKey、CryptImportKey、CryptExportKey | DPAPI、PROV_RSA_AES | 原题没问，不把来回成功当作系统级密钥保护 |
## 怎么复测

依据 [crypt.c](../../tools/nt-answers/crypt.c) 的固定输出，先比较每一行，只去掉行尾的 CR。依据 [crypt3.c](../../tools/nt-answers/crypt3.c) 的标准向量和往返检查，再找原题没有的区别。程序退出码为 0 只说明跑完了。错误码、长度和布尔结果都要看。

本机 `Darwin 27.2.0 arm64`。没另查芯片和其他进程的负载。用给定的 Wine 源码和底座，在工作目录里复制运行时、单独建管理目录。首次基线误用了目录内已有的 `target-cx/home`，那次不计。最终两组都用新建的 `target-cx/crypt143/home`。源码的副本分别不加补丁和依次 `patch -p1` 加 0260～0263。后者 9 个文件和开发副本用 `diff -qr` 比较，退出 0。四个补丁反向试打也都通过。

复用现有 Wine 构建树，指定给定的 GnuTLS 头文件、`HAVE_GNUTLS_CIPHER_INIT` 和加载路径 `@loader_path/../../libgnutls.30.dylib`，用 `nice make -j 4` 编两个 PE 架构的 bcrypt、ncrypt、crypt32、rsaenh 和 x86_64 的 bcrypt.so。运行时 libgnutls.30.dylib 与给定的 3.8.14 用 cmp 核过相同。没有新增 Mac 系统库或私有接口。新增的动态符号只有从已有 GnuTLS 句柄取的 `gnutls_privkey_verify_params`。PE 部分用了 Wine 已经静态链接的 LibTomCrypt，没有另引 nettle、hogweed 或复制源码。

编题用两个 MinGW 目标，各取一次下面 Makefile 里的 CC。运行时把 exe 放进本次管理目录的 `base/drive_c/t`。下面的 RT 指向装入对应产物的副本。原题另测 64、32 两份。仓库的 `scripts/build-wine.sh` 只在 `KEAINIE_BASE=1` 时用这组补丁。没重编整个 Rust 底座、没装默认运行时、没跑全仓检查或真实应用。

```make
# nice make -j 4，CC 取 x86_64-w64-mingw32-gcc 或 i686-w64-mingw32-gcc
crypt3.exe: tools/nt-answers/crypt3.c
	$(CC) -O2 -Wall -Wextra -static $< -o $@ -lbcrypt -lncrypt -lcrypt32 -ladvapi32
```

```sh
export CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_PROFILE_TEST_DEBUG=0 CARGO_TARGET_DIR="$PWD/target-cx"
export KEAINIE_BASE_HEADLESS=1 KEAINIE_HOME="$PWD/target-cx/crypt143/home" KEAINIE_BASE_LANG=en-US
KEAINIE_BASE_RT="$RT" "$RT/bin/keainie-base" --ntdll-start "$RT/lib/wine/x86_64-windows/ntdll.dll" 'C:\t\crypt3-64.exe' all
```

沙盒拒绝调整优先级，nice 自己继续执行了 make。底座也报告了跨进程放句柄受限。两项都没有提权或改用别的方式。实际 stderr 摘录如下，末行来自坏密文等负例。

```text
nice: setpriority: Operation not permitted
底座：别的进程往这个进程放不了句柄：Operation not permitted (os error 1)
GnuTLS error: Decryption has failed.
```

## 改了什么

| 补丁和依据 | 这次能做的 | 还要分清的边界 |
|---|---|---|
| [0260](../../base/wine-patches/0260-bcrypt-cng.patch)，[RFC 8017](https://www.rfc-editor.org/rfc/rfc8017) | 在临时副本上设 OAEP 和 PSS 参数，避免后一次 PKCS1 沿用。OAEP 支持 SHA1/256/384/512 和带零字节的 label。SHA1 和指定盐长的 PSS 用现有库补。RSA1/2/3 读写和公钥比对 | 1024 位和 SHA512 放不下 16 字节 OAEP 明文，按第 7.1 节最多为模数字节数减两倍摘要长度再减 2。错误码待真机。无填充 RSA 未补 |
| 0260，[FIPS 202](https://doi.org/10.6028/NIST.FIPS.202)、[SP 800-185](https://doi.org/10.6028/NIST.SP.800-185)、[BCryptFinishHash](https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcryptfinishhash) | SHA3 三种长度及 HMAC，SHAKE128/256，空函数名和定制串的 cSHAKE，固定输出 KMAC128/256，AES-CMAC、AES-GMAC | KMAC 测 32 字节输出。非空定制串、KMACXOF 和分次取出的兼容性未完成。未量到的 ObjectLength 不填猜测值 |
| 0260，[BCryptDeriveKey](https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcryptderivekey)、[BCryptKeyDerivation](https://learn.microsoft.com/windows/win32/api/bcrypt/nf-bcrypt-bcryptkeyderivation)、[RFC 7748](https://www.rfc-editor.org/rfc/rfc7748) | ECDSA/ECDH P-256/384/521 和具名曲线，ECDH curve25519。HASH、HMAC、TLS_PRF、TRUNCATE。PBKDF2、HKDF、SP800_108_CTR_HMAC | 双方相等只验证本机一致性。X25519 只测生成的密钥，没做 Windows blob。TLS PRF 测显式 0x0303。ECDSA 不支持 curve25519 |
| 0260，[SP 800-38 系列](https://csrc.nist.gov/projects/block-cipher-techniques/bcm)、[RFC 8439](https://www.rfc-editor.org/rfc/rfc8439)、[RFC 2268](https://www.rfc-editor.org/rfc/rfc2268) | AES CBC/ECB/CFB、GCM、CCM、XTS、包钥，ChaCha20-Poly1305，DES、3DES、3DES_112、RC2、RC4。CFB 测 1/2/8/16 字节，RC2 测 40/64/128 有效位。标签和包钥校验用库的 mem_neq，填充遍历末块 | 链式 GCM 一把钥匙同一时刻只留一条消息，只在开头传 AAD。末次验签前不能用前段明文。XTS 只处理一个不超过 16 MiB 的数据单元，16 字节调整值。DESX 未实现 |
| [0261](../../base/wine-patches/0261-ncrypt-pkcs8.patch)，[NCryptImportKey](https://learn.microsoft.com/windows/win32/api/ncrypt/nf-ncrypt-ncryptimportkey)、[RFC 5208](https://www.rfc-editor.org/rfc/rfc5208) | NCryptDecrypt、PKCS1、OAEP、RSA PKCS8。内层逐层验长度，导出要求允许明文导出 | 只做无属性、未加密、双素数的 RSA，算法标识带 NULL。没做带密码的容器、硬件钥匙和持久化策略 |
| [0262](../../base/wine-patches/0262-crypt32-protect.patch)，[CryptProtectMemory](https://learn.microsoft.com/windows/win32/api/dpapi/nf-dpapi-cryptprotectmemory) | CryptDecodeObjectEx 读 PKCS_PRIVATE_KEY_INFO。保护数据检查描述字长度、终止符和各字段边界，固定长度摘要逐字节比完。内存保护用本进程随机密钥，原地 XTS，以长度作调整值 | 只做 SAME_PROCESS。同长度相同内容会重复，不提供完整性，模块卸载后密钥丢失。CryptProtectData 仍用 Wine 格式，不能当作 Windows 用户密钥隔离或跨系统解密 |
| [0263](../../base/wine-patches/0263-rsaenh-import.patch)，[RSA/Schannel Key BLOBs](https://learn.microsoft.com/windows/win32/seccrypto/rsa-schannel-key-blobs) | 旧 CryptoAPI 先核对明文钥匙的长度字段和目标容量。RSA 交后端时把两个头的长度扣掉 | 测试用 PROV_RSA_AES 临时上下文，没写真实用户的密钥容器 |

## 对照结果

下面是最终重放后统计程序的输出。old、old32 分别为 64、32 位。对比只用 `splitlines()` 后同位置相等的行数。每组计时先跑一次热身，再取五次中位数。

```text
before old 86 58 / 86
before old32 86 58 / 86
before SHA256 1048576 4909.417 us
before SHA256 64 0.679 us
before AES128-CBC 1048576 3358.592 us
before AES128-CBC 64 0.7 us
before AES256-GCM 1048576 371.492 us
before AES256-GCM 64 0.62 us
after old 86 86 / 86
after old32 86 86 / 86
after SHA256 1048576 4857.658 us
after SHA256 64 0.656 us
after AES128-CBC 1048576 1362.054 us
after AES128-CBC 64 0.574 us
after AES256-GCM 1048576 374.312 us
after AES256-GCM 64 0.487 us
all 961 961 identical True
imports 64 samples 23 originals accepted 23 calls 12166
imports 32 samples 23 originals accepted 23 calls 12170
64 all 0
64 imports 0
32 all 0
32 imports 0
```

原题中同一把钥匙先签名、再加密。以 2048 位为例，前两行是改前，后两行是改后。

```text
pair_RSA_2048 seal c00000e5 256 open c00000e5 0 1
pair_RSA_2048 oaep c000000d 256 open c00000e5 0 1
pair_RSA_2048 seal 00000000 256 open 00000000 32 0
pair_RSA_2048 oaep 00000000 256 open 00000000 32 0
```

新题摘录。固定输入用 [RFC 4493](https://www.rfc-editor.org/rfc/rfc4493#section-4)、[RFC 3394](https://www.rfc-editor.org/rfc/rfc3394#section-4.1)、[RFC 6070](https://www.rfc-editor.org/rfc/rfc6070)、[RFC 5869 A.1](https://www.rfc-editor.org/rfc/rfc5869#appendix-A.1)、[NIST 示例](https://csrc.nist.gov/projects/cryptographic-standards-and-guidelines/example-values)和前表的标准。vector 的末位 1 表示和常量相同。agree 6 是 curve25519，末位 1 表示两端相同。changed 是改过标签的结果。对随机生成的密钥只列长度、结果和状态。

```text
tags GCM 00000000 12 12 16 1
tags CCM 00000000 12 4 16 2
fips 00000000 0
enum 00000000 42
hash KMAC128 0 00000000 e5780b0d3ea6f7d3a429c5706aa43a00fadbd7d49628839e3187243f456ee14e
pbkdf2 00000000 0c60c80f961f0e71f3a9b524af6012062fe037a6
derive HKDF 42 00000000 3cb25f25faacd57a90434f64d0362f2a2d2d0a90cf1a5a4c5db02d56ecc4c5bf34007208d5b887185865
agree 6 HASH 00000000 32 1
agree 6 HMAC 00000000 32 1
agree 6 TLS_PRF 00000000 48 1
agree 6 TRUNCATE 00000000 32 1
sig 2048 8 1 00000000 256 00000000 c000a000
sig 2048 8 512 c000000d 0 c000000d c000000d
rsa 2048 SHA256 1 short c0000023 256 seal 00000000 256 open 00000000 16 1 short c0000023 16 bad c00000e5
pkcs8 export 00000000 1
pkcs8 back 00000000 16 1
changed 0 16 c000a002
changed 1 16 c000a002
changed 2 16 c000a002
one-shot 00000000 1 1
chunk back 00000000 1
vector SHA256 00000000 1
vector GCM 00000000 1
vector CMAC 00000000 1
vector RC2 00000000 1
wrap 00000000 1fa68b0a8112b447aef34bd8fb5a7b829d3e862371d2cfe5
unwrap 00000000 1
protect 0 0 182
unprotect 0 0 0 1 1
unprotect 0 1 13 0 0
unprotect 0 2 13 0 0
protect 1 0 182
unprotect 1 0 0 1 1
unprotect 1 1 13 0 0
unprotect 1 2 13 0 0
memory 15 87 0 0
memory 16 0 1 1
capi 0 0 28 1
capi 1 0 28 1
```

## 属性和伪句柄

下面是底座 `properties` 段的实际返回。省略的 AlgorithmName 都返回表中的名字。数字是成功时的值，三元组依次为最小、最大、步长。失败项用十六进制状态，`02` 表示 C0000002，`BB` 表示 C00000BB。HashBlockLength、BlockLength、ObjectLength 和标签长度单位为字节，KeyLengths 为位。

| 算法 | ObjectLength | KeyLengths | BlockLength | HashBlockLength | AuthTagLength | PrimitiveType | PaddingSchemes | NotAProperty |
|---|---|---|---|---|---|---|---|---|
| MD2 | 270 | 02 | 02 | 16 | 02 | 02 | 02 | 02 |
| MD4 | 270 | 02 | 02 | 64 | 02 | 02 | 02 | 02 |
| MD5 | 274 | 02 | 02 | 64 | 02 | 02 | 02 | 02 |
| SHA1 | 278 | 02 | 02 | 64 | 02 | 02 | 02 | 02 |
| SHA256 | 286 | 02 | 02 | 64 | 02 | 02 | 02 | 02 |
| SHA384、SHA512 | 382 | 02 | 02 | 128 | 02 | 02 | 02 | 02 |
| SHA3-256、SHAKE256、CSHAKE256、KMAC256 | BB | 02 | 02 | 136 | 02 | 02 | 02 | 02 |
| SHA3-384 | BB | 02 | 02 | 104 | 02 | 02 | 02 | 02 |
| SHA3-512 | BB | 02 | 02 | 72 | 02 | 02 | 02 | 02 |
| SHAKE128、CSHAKE128、KMAC128 | BB | 02 | 02 | 168 | 02 | 02 | 02 | 02 |
| AES-CMAC、AES-GMAC | BB | 02 | 02 | 16 | 02 | 02 | 02 | 02 |
| RSA | BB | 02 | 02 | 02 | 02 | 02 | 30 | 02 |
| RSA_SIGN、DH、ECDH、ECDSA、ECDH_P256、ECDH_P384、ECDH_P521、ECDSA_P256、ECDSA_P384、ECDSA_P521、RNG、HKDF、SP800_108_CTR_HMAC | BB | 02 | 02 | 02 | 02 | 02 | 02 | 02 |
| DSA | BB | 02 | 02 | 02 | 02 | 02 | BB | 02 |
| AES | 654 | 128 256 64 | 16 | 02 | BB | 02 | 02 | 02 |
| XTS-AES | BB | 256 512 256 | 16 | BB | BB | BB | BB | BB |
| CHACHA20_POLY1305 | BB | 02 | 1 | 02 | 16 16 0 | 02 | 02 | 02 |
| DES | BB | 64 64 0 | 8 | 02 | 02 | 02 | 02 | 02 |
| 3DES | 522 | 192 192 0 | 8 | 02 | 02 | 02 | 02 | 02 |
| 3DES_112 | BB | 128 128 0 | 8 | 02 | 02 | 02 | 02 | 02 |
| RC2 | BB | BB | 8 | 02 | 02 | 02 | 02 | 02 |
| RC4 | 654 | 02 | 1 | 02 | 02 | 02 | 02 | 02 |
| PBKDF2 | 618 | 0 16384 8 | BB | 02 | 02 | 02 | 02 | 02 |

AES 默认模式与 GCM、CCM 分开问，后两者见上面的 tags。算法枚举报 42 项。EnumProviders 只列内置提供程序。GetFipsAlgorithmMode 沿用 Wine 的 FALSE，不能据此声称通过 FIPS 认证。下面列出全部打不开的算法名，以及按 Learn 编号问 AlgorithmName 失败的槽位。编号是十进制序号，包括保留位，不是指针。

```text
prop DESX c0000002
prop SP800_56A_CONCAT c0000002
prop CAPI_KDF c0000002
prop TLS1_1_KDF c0000002
prop TLS1_2_KDF c0000002
pseudo 34 c0000008 - c0000008 -
pseudo 35 c0000008 - c0000008 -
pseudo 36 c0000008 - c0000008 -
pseudo 50 c0000008 - c0000008 -
pseudo 53 c0000008 - c0000008 -
pseudo 54 c0000008 - c0000008 -
pseudo 55 c0000008 - c0000008 -
pseudo 58 c0000008 - c0000008 -
pseudo 69 c0000008 - c0000008 -
pseudo 70 c0000008 - c0000008 -
pseudo 71 c0000008 - c0000008 -
pseudo 72 c0000008 - c0000008 -
pseudo 73 c0000008 - c0000008 -
pseudo 74 c0000008 - c0000008 -
```

## 外来字节

依据各 blob 的导出结果，每次把临时样本末尾紧贴不可访问页。对长度 n 做 0 到 n−1 字节的截断，再依次对每个字节异或 FF，最后喂原样本。每个样本有 2n 次变异，valid 表示原样本能读回。DER 还检查版本、RSA OID 和内层序列。改动后的数据有的仍然合法，不以一律拒绝为目标。两个架构合计 24,336 次变异，数量差来自随机生成的 DER 长度。

旧 CryptoAPI 加入测试时，未加 0263 的版本在 acquire 后报读保护页错误，退出 5。根因是明文钥匙的长度字段尚未读全就用了它。修复后两个架构都跑完。保护页只能发现触及页边界的访问，没有跑内存检测器，不能据此证明所有路径都不越界。DSA 私钥导出没实现，没拿到样本。下面是最后一次 64 位输出摘录。

```text
import RSAPUBLICBLOB 0 310 done valid 1
import RSAPRIVATEBLOB 0 566 done valid 1
import RSAFULLPRIVATEBLOB 0 1206 done valid 1
import KeyDataBlob 1 56 done valid 1
import Rfc3565KeyWrapBlob 1 48 done valid 1
import OpaqueKeyBlob 1 40 done valid 1
import PKCS8_PRIVATEKEY 2 1266 done valid 1
import DER 3 1266 done valid 1
import ECCPUBLICBLOB 0 144 done valid 1
import ECCPRIVATEBLOB 0 208 done valid 1
import ECCPUBLICBLOB 0 208 done valid 1
import ECCPRIVATEBLOB 0 304 done valid 1
import ECCPUBLICBLOB 0 280 done valid 1
import ECCPRIVATEBLOB 0 412 done valid 1
import DSAPUBLICBLOB 0 872 done valid 1
sample DSA DSAPRIVATEBLOB c0000002 0
import DHPUBLICBLOB 0 784 done valid 1
import DHPRIVATEBLOB 0 1040 done valid 1
import DPAPI 4 364 done valid 1
import PLAINTEXTKEYBLOB 5 56 done valid 1
import PLAINTEXTKEYBLOB 5 56 done valid 1
import PRIVATEKEYBLOB 5 1192 done valid 1
import CAPIPRIVATEBLOB 0 1192 done valid 1
import PUBLICKEYBLOB 5 296 done valid 1
```

## 快慢

依据同一份 64 位 `bench`，在循环外打开算法、创建密钥，用 QueryPerformanceCounter 量每次调用的平均微秒。每轮 1 MiB 取 24 次，64 字节取 20,000 次。SHA256 用 BCryptHash，CBC 用 128 位钥匙不填充，GCM 用 256 位钥匙、12 字节 nonce、16 字节标签，无 AAD。先测改前，再测补丁重放后。所有计时行状态都是 00000000。

| 算法 | 字节 | 改前 μs | 改后 μs | 耗时变化 |
|---|---:|---:|---:|---:|
| SHA256 | 1048576 | 4909.417 | 4857.658 | -1.1% |
| SHA256 | 64 | 0.679 | 0.656 | -3.4% |
| AES128-CBC | 1048576 | 3358.592 | 1362.054 | -59.4% |
| AES128-CBC | 64 | 0.700 | 0.574 | -18.0% |
| AES256-GCM | 1048576 | 371.492 | 374.312 | +0.8% |
| AES256-GCM | 64 | 0.620 | 0.487 | -21.5% |

从调用点数，1 MiB 无填充 CBC 的数据调用从逐块 65,536 次变为 1 次，重置 IV 另算。单包 GCM 的重置、附加数据、加解密、取标签合成一次 Unix 调用。SHA256 原就在 PE 端，单次调用省去了分配句柄。大包 GCM 略慢，SHA256 变化小，没做统计显著性检验。

原始每轮平均值如下，同一行最左的数字是热身。初测另用了早期探针，输入初始化不同，作废，另列在末尾。

```text
before SHA256 1048576 4991.792 4982.304 4949.842 4883.442 4891.446 4909.417
before SHA256 64 0.692 0.693 0.676 0.679 0.686 0.668
before AES128-CBC 1048576 3360.729 3349.037 3451.679 3309.112 3358.592 3439.700
before AES128-CBC 64 0.735 0.739 0.686 0.688 0.701 0.700
before AES256-GCM 1048576 378.275 379.183 371.492 368.829 359.179 375.312
before AES256-GCM 64 0.621 0.643 0.614 0.620 0.651 0.620
after SHA256 1048576 4855.208 4851.342 4865.058 4853.321 4858.025 4857.658
after SHA256 64 0.654 0.657 0.656 0.655 0.655 0.656
after AES128-CBC 1048576 1342.833 1380.396 1426.087 1361.562 1362.054 1344.196
after AES128-CBC 64 0.575 0.566 0.578 0.569 0.574 0.575
after AES256-GCM 1048576 374.562 374.846 376.396 374.312 373.317 373.875
after AES256-GCM 64 0.488 0.483 0.482 0.488 0.495 0.487
初测作废
SHA256 1048576 00000000 5228.446 us
SHA256 64 00000000 0.733 us
AES128-CBC 1048576 00000000 12839.246 us
AES128-CBC 64 00000000 5.538 us
AES256-GCM 1048576 00000000 410.129 us
AES256-GCM 64 00000000 0.668 us
SHA256 1048576 00000000 4958.996 us
SHA256 64 00000000 0.681 us
AES128-CBC 1048576 00000000 3431.083 us
AES128-CBC 64 00000000 0.713 us
AES256-GCM 1048576 00000000 370.358 us
AES256-GCM 64 00000000 0.628 us
SHA256 1048576 00000000 4887.679 us
SHA256 64 00000000 0.692 us
AES128-CBC 1048576 00000000 3414.721 us
AES128-CBC 64 00000000 0.713 us
AES256-GCM 1048576 00000000 387.833 us
AES256-GCM 64 00000000 0.645 us
```

## 待真机

先在 Server 2025 用 32、64 位分别运行 `crypt3.exe all`，输出分开保存。也可以单跑 `properties pseudo algorithms providers hashes kdfs curves rsa pkcs8 ciphers auth chunks vectors wrap dpapi capi` 中任一段。`imports` 和 `bench` 独立运行，样本长度、耗时不逐行比较。请先回传以下各段。

1. `ciphers`。DESX 的 24 字节输入能否打开并加密，三个模式分别输出什么？缺少 Windows 钥匙排列依据，先不猜。CFB 非整块反馈、XTS 的 IV、RC2 默认有效位数也待核对。
2. `properties pseudo algorithms providers`。新算法对象大小、PrimitiveType、错属性、伪句柄和枚举顺序各如何回答？现有表没覆盖的 SP800_56A_CONCAT、CAPI_KDF、TLS1_1_KDF、TLS1_2_KDF 仍打不开。
3. `rsa pkcs8 curves kdfs`。坏密文、短缓冲、过长盐、命名曲线的长度和错误码是什么？X25519 各 KDF 的跨端字节序还需要固定的公开测试密钥和 Windows 计算结果，不能只看两端相等。
4. `hashes auth chunks dpapi`。SHAKE 和 cSHAKE 的名字、用 HMAC 标志时的返回、标签长度集合、跨调用状态、错误熵和损坏描述字如何处理？非空定制串和 KMACXOF 另需确认公开属性和调用方法。

未拿到 Windows 新答案前保持 B143 打开。清单也有两处资料缺口，第三方 OpenSSL CNG provider 只核到公开说明，libgit2 的独立散列后端没核到源码。没有读微软 .NET 实现，也没有跑 .NET、HTTPS、SSH 或证书链的端到端测试。
