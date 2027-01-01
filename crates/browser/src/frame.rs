//! Native messaging framing: length prefix and payload.

use std::io;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

/// Reads a message. Oversized ones are rejected by their length.
pub async fn read(from: &mut (impl AsyncRead + Unpin), most: usize) -> io::Result<Vec<u8>> {
    let mut length = [0; 4];
    from.read_exact(&mut length).await?;
    let length = u32::from_ne_bytes(length);
    if usize::try_from(length).map_or(true, |l| l > most) {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    // Don't preallocate, the length is untrusted.
    let mut message = Vec::new();
    from.take(length.into()).read_to_end(&mut message).await?;
    if message.len() as u64 == u64::from(length) {
        Ok(message)
    } else {
        Err(io::ErrorKind::UnexpectedEof.into())
    }
}

pub async fn write(to: &mut (impl AsyncWrite + Unpin), message: &[u8]) -> io::Result<()> {
    let length = u32::try_from(message.len()).map_err(|_| io::ErrorKind::FileTooLarge)?;
    to.write_all(&length.to_ne_bytes()).await?;
    to.write_all(message).await?;
    to.flush().await
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, reason = "a failed test should stop")]

    use super::*;

    #[tokio::test]
    async fn a_message_comes_back_whole_or_not_at_all() {
        let mut sent = Vec::new();
        write(&mut sent, "привіт".as_bytes()).await.unwrap();
        assert_eq!(read(&mut &*sent, 100).await.unwrap(), "привіт".as_bytes());
        let kind = |r: io::Result<Vec<u8>>| r.unwrap_err().kind();
        assert_eq!(kind(read(&mut &*sent, 11).await), io::ErrorKind::FileTooLarge);
        for end in 0..sent.len() {
            assert_eq!(
                kind(read(&mut &sent[..end], 100).await),
                io::ErrorKind::UnexpectedEof
            );
        }
        assert_eq!(
            kind(read(&mut &[0xff_u8; 9][..], 100).await),
            io::ErrorKind::FileTooLarge
        );
    }
}
