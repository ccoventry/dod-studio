use super::*;
use crate::nom_helper::nom_fail;

impl Doer for SvcDirector {
    fn id(&self) -> u8 {
        51
    }

    fn parse(i: &[u8], _: AuxRefCell) -> Result<Self> {
        // https://github.com/ValveSoftware/halflife/blob/b1b5cf5892918535619b2937bb927e46cb097ba1/common/hltv.h#L17-L35
        let (i, (length, command)) = (le_u8, le_u8).parse(i)?;
        // `length` counts the command byte, so 0 is not a message: refuse it
        // rather than underflow, which panics in dev builds and reads 255
        // bytes of whatever follows in release (#1976).
        let Some(message_len) = length.checked_sub(1) else {
            return nom_fail("SvcDirector: a length of 0 leaves no room for its command byte");
        };
        let (i, message) = take(message_len)(i)?;

        Ok((
            i,
            SvcDirector {
                length,
                command,
                message: message.into(),
            },
        ))
    }

    fn write(&self, _: AuxRefCell) -> ByteVec {
        let mut writer = ByteWriter::new();

        writer.append_u8(self.id());

        writer.append_u8(self.length);
        writer.append_u8(self.command);
        writer.append_u8_slice(self.message.as_slice());

        writer.data
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::types::Aux;

    fn aux() -> AuxRefCell {
        Rc::new(RefCell::new(Aux::new_raw()))
    }

    #[test]
    fn a_director_message_of_length_0_is_a_parse_error() {
        // Length 0, command 3, then bytes that must not be read as its body.
        let body = [0u8, 3, 0xAA, 0xBB, 0xCC];

        assert!(SvcDirector::parse(&body, aux()).is_err());
    }

    #[test]
    fn a_director_message_of_length_1_has_a_command_and_no_body() {
        let body = [1u8, 3, 0xAA];

        let (rest, director) = SvcDirector::parse(&body, aux()).unwrap();

        assert_eq!(rest, [0xAA]);
        assert_eq!(director.command, 3);
        assert!(director.message.is_empty());
    }
}
