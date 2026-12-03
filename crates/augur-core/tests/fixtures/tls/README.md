Test-only certificates for the `localapi` tests. They protect nothing; the key is here so a test
server can use the leaf certificates. They copy the shape of Riot's: `root.pem` is a v1
certificate signed with SHA-1, `leaf-v1-sha1.pem` is a v1 leaf it signed with SHA-1,
`leaf-v3-sha256.pem` a v3 leaf it signed with SHA-256, and `leaf-impostor.pem` a leaf from another
key that uses the same root name. All leaves are named `rclient`. To make them again:

    openssl req -new -newkey rsa:2048 -nodes -keyout /tmp/root.key -subj "/C=US/O=Augur Tests/CN=Augur Test Root" -out /tmp/root.csr
    openssl x509 -req -in /tmp/root.csr -signkey /tmp/root.key -sha1 -days 36500 -out root.pem
    openssl req -new -newkey rsa:2048 -nodes -keyout leaf.key -subj "/CN=rclient" -out /tmp/leaf.csr
    openssl x509 -req -in /tmp/leaf.csr -CA root.pem -CAkey /tmp/root.key -set_serial 2 -sha1 -days 36500 -out leaf-v1-sha1.pem
    printf 'basicConstraints=CA:FALSE\nextendedKeyUsage=serverAuth\n' > /tmp/v3.ext
    openssl x509 -req -in /tmp/leaf.csr -CA root.pem -CAkey /tmp/root.key -set_serial 3 -sha256 -days 36500 -extfile /tmp/v3.ext -out leaf-v3-sha256.pem
    openssl req -new -newkey rsa:2048 -nodes -keyout /tmp/other.key -subj "/C=US/O=Augur Tests/CN=Augur Test Root" -out /tmp/other.csr
    openssl x509 -req -in /tmp/other.csr -signkey /tmp/other.key -sha1 -days 36500 -out /tmp/other.pem
    openssl x509 -req -in /tmp/leaf.csr -CA /tmp/other.pem -CAkey /tmp/other.key -set_serial 4 -sha256 -days 36500 -extfile /tmp/v3.ext -out leaf-impostor.pem
