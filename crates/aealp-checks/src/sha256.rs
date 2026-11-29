//! SHA-256 of a byte string, by the `sha2` crate, so that the check D6 can hash the files under the
//! skill paths. The test vectors below hold the digests of the published examples, of the lengths
//! around a block boundary, and of messages of a million bytes and more.

use sha2::{Digest, Sha256};

/// The digest of `data` as 64 lower-case hexadecimal digits.
#[must_use]
pub fn hex(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}

#[cfg(test)]
mod tests {
    use super::hex;

    #[test]
    fn the_digests_of_the_published_test_vectors() {
        assert_eq!(
            hex(b""),
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
        );
        assert_eq!(
            hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        assert_eq!(
            hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
        );
        assert_eq!(
            hex(&vec![b'a'; 1_000_000]),
            "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0"
        );
    }

    #[test]
    fn the_lengths_around_a_block_boundary() {
        // Reference digests of that many bytes of `a`, from another implementation: the padding of
        // a message that leaves 55, 56 or 63 bytes in its last block, a whole block, and the same
        // one block on.
        for (length, digest) in [
            (
                55,
                "9f4390f8d30c2dd92ec9f095b65e2b9ae9b0a925a5258e241c9f1e910f734318",
            ),
            (
                56,
                "b35439a4ac6f0948b6d6f9e3c6af0f5f590ce20f1bde7090ef7970686ec6738a",
            ),
            (
                57,
                "f13b2d724659eb3bf47f2dd6af1accc87b81f09f59f2b75e5c0bed6589dfe8c6",
            ),
            (
                58,
                "d5c039b748aa64665782974ec3dc3025c042edf54dcdc2b5de31385b094cb678",
            ),
            (
                63,
                "7d3e74a05d7db15bce4ad9ec0658ea98e3f06eeecf16b4c6fff2da457ddc2f34",
            ),
            (
                64,
                "ffe054fe7ae0cb6dc65c3af9b61d5209f439851db43d0ba5997337df154668eb",
            ),
            (
                65,
                "635361c48bb9eab14198e76ea8ab7f1a41685d6ad62aa9146d301d4f17eb0ae0",
            ),
            (
                119,
                "31eba51c313a5c08226adf18d4a359cfdfd8d2e816b13f4af952f7ea6584dcfb",
            ),
            (
                120,
                "2f3d335432c70b580af0e8e1b3674a7c020d683aa5f73aaaedfdc55af904c21c",
            ),
            (
                121,
                "e9615320128cc7a3d6078e9af05603188e5ccbf0d07d8b735d3df5e8e0c1281f",
            ),
            (
                128,
                "6836cf13bac400e9105071cd6af47084dfacad4e5e302c94bfed24e013afb73e",
            ),
        ] {
            assert_eq!(hex(&vec![b'a'; length]), digest, "{length} bytes");
        }
    }

    #[test]
    fn the_lengths_around_and_above_a_million_bytes() {
        // The published vector of a million `a` is in the first test. These are the lengths above
        // it, from another implementation: one byte more, two more, and two million.
        for (length, digest) in [
            (
                1_000_001,
                "9710f0882e9694259bf237c37b53b170f63b30b2addce6d498107ab6e4f9c3a5",
            ),
            (
                1_000_002,
                "55c53bb8b39fef80b70a80e5098bd7d2dfdbee80f083c0bb2bb77648b3623f45",
            ),
            (
                2_000_000,
                "bcf7f9d1b4311c3352e60502255ce09a6744df84e8f2c89f79c4b5d74933a95a",
            ),
        ] {
            assert_eq!(hex(&vec![b'a'; length]), digest, "{length} bytes");
        }
    }
}
