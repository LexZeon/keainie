// SPDX-License-Identifier: MIT
// base/deps.sh 编完把加密库真用一遍：几种密钥生成、签名、验，再在一个进程里走 TLS 1.2、1.3 各一遍握手、来回说一句话。
// 2026-12-26：GitHub 上（Xcode 16.4）编的 gmp 跳错了地方，一生成 RSA 密钥就崩；库编得出、装得上、认得出版本，没真用过就看不出来。
#include <gnutls/gnutls.h>
#include <gnutls/abstract.h>
#include <gnutls/x509.h>
#include <pthread.h>
#include <stdio.h>
#include <string.h>
#include <sys/socket.h>
#include <time.h>

static int bad;
static void must(const char *what, int answer) {
    if (answer < 0) { printf("%s：%s\n", what, gnutls_strerror(answer)); bad = 1; }
}

static gnutls_certificate_credentials_t server_side, client_side;
static const char *priority;

// 一头握手，说一句、听一句
static void *talk(void *end) {
    int fd = ((int *)end)[0], server = ((int *)end)[1];
    char heard[8] = "";
    gnutls_session_t s;
    must("开会话", gnutls_init(&s, server ? GNUTLS_SERVER : GNUTLS_CLIENT));
    must("协议", gnutls_priority_set_direct(s, priority, NULL));
    must("证书", gnutls_credentials_set(s, GNUTLS_CRD_CERTIFICATE, server ? server_side : client_side));
    if (!server) {
        gnutls_server_name_set(s, GNUTLS_NAME_DNS, "check.example", 13);
        gnutls_session_set_verify_cert(s, "check.example", 0);
    }
    gnutls_transport_set_int(s, fd);
    int r;
    do r = gnutls_handshake(s); while (r < 0 && !gnutls_error_is_fatal(r));
    must(server ? "握手（服务这头）" : "握手（客户这头）", r);
    if (r >= 0) {
        must("说", (int)gnutls_record_send(s, server ? "right" : "hello", 5));
        must("听", (int)gnutls_record_recv(s, heard, 5));
        if (strcmp(heard, server ? "hello" : "right")) { printf("听到的不对：%s\n", heard); bad = 1; }
    }
    gnutls_deinit(s);
    shutdown(fd, SHUT_RDWR);
    return NULL;
}

int main(void) {
    static const struct { gnutls_pk_algorithm_t kind; unsigned bits; gnutls_sign_algorithm_t sign; } keys[] = {
        {GNUTLS_PK_RSA, 1024, GNUTLS_SIGN_RSA_SHA256}, {GNUTLS_PK_RSA, 2048, GNUTLS_SIGN_RSA_SHA256}, {GNUTLS_PK_RSA, 3072, GNUTLS_SIGN_RSA_PSS_SHA256},
        {GNUTLS_PK_ECDSA, GNUTLS_CURVE_TO_BITS(GNUTLS_ECC_CURVE_SECP256R1), GNUTLS_SIGN_ECDSA_SHA256},
        {GNUTLS_PK_ECDSA, GNUTLS_CURVE_TO_BITS(GNUTLS_ECC_CURVE_SECP384R1), GNUTLS_SIGN_ECDSA_SHA384},
        {GNUTLS_PK_EDDSA_ED25519, GNUTLS_CURVE_TO_BITS(GNUTLS_ECC_CURVE_ED25519), GNUTLS_SIGN_EDDSA_ED25519},
    };
    static const char *ways[] = {"NORMAL:-VERS-ALL:+VERS-TLS1.2:-KX-ALL:+ECDHE-RSA", "NORMAL:-VERS-ALL:+VERS-TLS1.2:-KX-ALL:+DHE-RSA", "NORMAL:-VERS-ALL:+VERS-TLS1.2:-KX-ALL:+RSA", "NORMAL:-VERS-ALL:+VERS-TLS1.3"};
    const gnutls_datum_t words = {(unsigned char *)"keainie", 7};
    for (unsigned i = 0; i < sizeof(keys) / sizeof(*keys); i++) {
        gnutls_privkey_t key;
        gnutls_pubkey_t half;
        gnutls_datum_t signature = {0};
        gnutls_privkey_init(&key);
        gnutls_pubkey_init(&half);
        must("生成密钥", gnutls_privkey_generate(key, keys[i].kind, keys[i].bits, 0));
        must("签名", gnutls_privkey_sign_data2(key, keys[i].sign, 0, &words, &signature));
        must("公钥", gnutls_pubkey_import_privkey(half, key, 0, 0));
        must("验", gnutls_pubkey_verify_data2(half, keys[i].sign, 0, &words, &signature));
        if (signature.size) signature.data[signature.size / 2] ^= 1;
        if (gnutls_pubkey_verify_data2(half, keys[i].sign, 0, &words, &signature) >= 0) { printf("改过的签名也验过了\n"); bad = 1; }
    }
    gnutls_x509_privkey_t key;
    gnutls_x509_crt_t paper;
    gnutls_x509_privkey_init(&key);
    gnutls_x509_crt_init(&paper);
    must("证书的密钥", gnutls_x509_privkey_generate(key, GNUTLS_PK_RSA, 2048, 0));
    gnutls_x509_crt_set_version(paper, 3);
    gnutls_x509_crt_set_serial(paper, "\1", 1);
    gnutls_x509_crt_set_activation_time(paper, time(NULL) - 3600);
    gnutls_x509_crt_set_expiration_time(paper, time(NULL) + 3600);
    gnutls_x509_crt_set_dn_by_oid(paper, GNUTLS_OID_X520_COMMON_NAME, 0, "check.example", 13);
    gnutls_x509_crt_set_subject_alt_name(paper, GNUTLS_SAN_DNSNAME, "check.example", 13, GNUTLS_FSAN_SET);
    gnutls_x509_crt_set_basic_constraints(paper, 1, 0);
    must("证书的公钥", gnutls_x509_crt_set_key(paper, key));
    must("给证书签名", gnutls_x509_crt_sign2(paper, paper, key, GNUTLS_DIG_SHA256, 0));
    gnutls_certificate_allocate_credentials(&server_side);
    gnutls_certificate_allocate_credentials(&client_side);
    must("服务这头用证书", gnutls_certificate_set_x509_key(server_side, &paper, 1, key));
    gnutls_certificate_set_known_dh_params(server_side, GNUTLS_SEC_PARAM_MEDIUM);
    must("客户这头信它", gnutls_certificate_set_x509_trust(client_side, &paper, 1));
    for (unsigned i = 0; !bad && i < sizeof(ways) / sizeof(*ways); i++) {
        int pair[2];
        pthread_t server;
        priority = ways[i];
        socketpair(AF_UNIX, SOCK_STREAM, 0, pair);
        int ends[2][2] = {{pair[0], 1}, {pair[1], 0}};
        pthread_create(&server, NULL, talk, ends[0]);
        talk(ends[1]);
        pthread_join(server, NULL);
        if (bad) printf("  走的是 %s\n", priority);
    }
    printf(bad ? "加密库不对\n" : "加密库真用过一遍：%s\n", gnutls_check_version(NULL));
    return bad;
}
