use crate::ParseError;
use crate::primitives::{ChannelDataMask, ChannelValue, ID4, SubChunkHeader, VX};
use crate::utils::{read_aligned_nullstring, write_aligned_nullstring, write_subchunk};
use binrw::{BinRead, BinResult, BinWrite, Endian, NullString};
use bitflags::bitflags;
use std::fmt;
use std::io::{Read, Seek, Write};
use std::str::FromStr;

#[derive(BinWrite, Debug)]
#[bw(big)]
pub struct Bake {
    pub reference: u32,

    pub sample_count: u32,

    pub start_time: f32,
    
    pub samples_per_second: f32,

    #[bw(align_after = 2)]
    pub name: NullString,

    // The value type of the sample data, 'integer', 'matrix4' etc: see lxvalue.h
    #[bw(align_after = 2)]
    pub kind: NullString,

    // It looks like one can through the api create new custom value types so to
    // support this we will just store the raw byte and let the end user deal with
    // how to read the different types. We could in the future make a helper parsing
    // all the known default ones that comes with Modo by default.
    pub samples: Vec<u8>,
}

impl BinRead for Bake {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let reference = u32::read_be(reader)?;
        let sample_count = u32::read_be(reader)?;
        let start_time = f32::read_be(reader)?;
        let samples_per_second = f32::read_be(reader)?;
        let name = read_aligned_nullstring(reader)?;
        let kind = read_aligned_nullstring(reader)?;

        // We know the size of the fixed fields to be 16 bytes, then we have two
        // nullstrings that we have to ensure size accounts for the one or two
        // padding null bytes.
        let sample_size = size as usize - (16 + ((name.len() + 2) & !1) + ((kind.len() + 2) & !1));
        let mut samples = vec![0u8; sample_size];
        reader.read_exact(&mut samples)?;

        Ok(Bake {
            reference,
            sample_count,
            start_time,
            samples_per_second,
            name,
            kind,
            samples
        })
    }
}

#[derive(BinRead, BinWrite, Debug, PartialEq, Eq)]
#[br(big, repr=u32)]
#[bw(big, repr=u32)]
pub enum EnvelopeKind {
    Float,
    Integer,
}

impl fmt::Display for EnvelopeKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EnvelopeKind::Float => write!(f, "float"),
            EnvelopeKind::Integer => write!(f, "integer"),
        }
    }
}

bitflags! {
    #[derive(Debug, PartialEq, Eq)]
    pub struct Slope: u16 {
            const Direct        = 0b0000_0001;
            const Automatic     = 0b0000_0010;
            const LinearIn      = 0b0000_0100;
            const LinearOut     = 0b0000_1000;
            const Flat          = 0b0001_0000;
            const AutoFlat      = 0b0010_0000;
            const Stepped       = 0b0100_0000;
            const SmoothFlat    = 0b1000_0000;
    }
}

#[derive(BinRead, BinWrite, Debug, PartialEq, Eq)]
#[br(big, repr=u16)]
#[bw(big, repr=u16)]
pub enum Weight {
    Manual = 0,
    Automatic = 256,
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big)]
#[bw(big)]
pub struct TangentIn {
    #[br(map = |x: u16| Slope::from_bits_retain(x))]
    #[bw(map = |x: &Slope| x.bits())]
    pub slope_type: Slope,
    pub weight_type: Weight,
    pub weight: f32,
    pub slope: f32,
    pub value: f32,
}

impl TangentIn {
    pub fn new(
        slope_type: Slope,
        weight_type: Weight,
        weight: f32,
        slope: f32,
        value: f32,
    ) -> TangentIn {
        TangentIn {
            slope_type,
            weight_type,
            weight,
            slope,
            value,
        }
    }
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big)]
#[bw(big)]
pub struct TangentOut {
    #[br(map = |x: u32| Break::from_bits_retain(x))]
    #[bw(map = |x: &Break| x.bits())]
    pub breaks: Break,
    #[br(map = |x: u16| Slope::from_bits_retain(x))]
    #[bw(map = |x: &Slope| x.bits())]
    pub slope_type: Slope,
    pub weight_type: Weight,
    pub weight: f32,
    pub slope: f32,
    pub value: f32,
}

impl TangentOut {
    pub fn new(
        breaks: Break,
        slope_type: Slope,
        weight_type: Weight,
        weight: f32,
        slope: f32,
        value: f32,
    ) -> TangentOut {
        TangentOut {
            breaks,
            slope_type,
            weight_type,
            weight,
            slope,
            value,
        }
    }
}

bitflags! {
    #[derive(Debug, PartialEq, Eq)]
    pub struct Break: u32 {
        const Value = 1;
        const Slope = 2;
        const Weight = 4;
    }
}

#[derive(BinRead, BinWrite, Debug, Clone, Copy, PartialEq, Eq)]
#[br(big, repr=u16)]
#[bw(big, repr=u16)]
pub enum Behaviour {
    Reset,
    Constant,
    Repeat,
    Oscillate,
    OffsetRepeat,
    Linear,
    None,
}

#[derive(BinRead, BinWrite, Debug)]
pub struct Pre {
    pub behaviour: Behaviour,
}

#[derive(BinRead, BinWrite, Debug)]
pub struct Post {
    pub behaviour: Behaviour,
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big)]
#[bw(big)]
pub struct Key {
    pub time: f32,
    pub value: f32,
}

impl Key {
    pub fn new(time: f32, value: f32) -> Self { Key { time, value, } }
}

///
/// The flags sub-sub-chunk contains client-specific flags for the keyframe. These are deprecated,
/// and are not used in any form in any version of modo. Any FLAG chunk found can simply be ignored.
///
#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct Flag {
    pub flag: u32,
}

#[derive(Debug)]
pub enum EnvelopeSubchunk {
    Pre(Pre),
    Post(Post),
    Key(Key),
    TangentIn(TangentIn),
    TangentOut(TangentOut),
    Flag(Flag),
    Unknown((SubChunkHeader, Vec<u8>)),
}

///
/// # Envelope Chunk
///
/// The ENVL chunk describes an envelope applied to an item. In modo, envelopes define the keys of
/// gradients and for normal keyframed animation. Note that this is not the same as the LWO2
/// envelope chunk. The envelope contains three sub-chunks representing the spline, TANI, TANO
/// and KEY, as well as the behavior chunks PRE and POST.
///
/// The spline type used in modo is a variation on the bezier spline. The specific implementation
/// is not currently documented, but it should be close enough to standard bezier curves for you to
/// use that at the moment.
///
#[derive(Debug)]
pub struct Envelope {
    /// Index of this Envelope chunk
    pub index: VX,

    pub kind: EnvelopeKind,

    // Container for all subchunks
    subchunks: Vec<EnvelopeSubchunk>,
}

impl Envelope {
    pub fn pre(&self) -> Option<&Behaviour> {
        self.subchunks.iter().find_map(|c| match c {
            EnvelopeSubchunk::Pre(pre) => Some(&pre.behaviour),
            _ => None
        })
    }

    pub fn post(&self) -> Option<&Behaviour> {
        self.subchunks.iter().find_map(|c| match c {
            EnvelopeSubchunk::Post(post) => Some(&post.behaviour),
            _ => None
        })
    }

    pub fn keys(&self) -> impl Iterator<Item = &Key> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            EnvelopeSubchunk::Key(key) => Some(key),
            _ => None,
        })
    } 

    pub fn tangents_in(&self) -> impl Iterator<Item = &TangentIn> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            EnvelopeSubchunk::TangentIn(tani) => Some(tani),
            _ => None,
        })
    } 

    pub fn tangents_out(&self) -> impl Iterator<Item = &TangentOut> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            EnvelopeSubchunk::TangentOut(tano) => Some(tano),
            _ => None,
        })
    } 

    pub fn flags(&self) -> impl Iterator<Item = &Flag> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            EnvelopeSubchunk::Flag(flag) => Some(flag),
            _ => None,
        })
    } 
}

impl BinRead for Envelope {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
        )->BinResult<Self> {
        let start = reader.stream_position()?;

        // Fixed fields
        let index = VX::read_be(reader)?;
        let kind = EnvelopeKind::read_be(reader)?;

        let mut subchunks: Vec<EnvelopeSubchunk> = vec![];

        while reader.stream_position()? - start < size as u64 {
            let header = SubChunkHeader::read_be(reader)?;
            let pos = reader.stream_position()?;

            match header.kind.as_str() {
                "PRE " => subchunks.push(EnvelopeSubchunk::Pre(Pre::read_be(reader)?)),
                "POST" => subchunks.push(EnvelopeSubchunk::Post(Post::read_be(reader)?)),
                "KEY " => subchunks.push(EnvelopeSubchunk::Key(Key::read_be(reader)?)),
                "TANI" => subchunks.push(EnvelopeSubchunk::TangentIn(TangentIn::read_be(reader)?)),
                "TANO" => subchunks.push(EnvelopeSubchunk::TangentOut(TangentOut::read_be(reader)?)),
                "FLAG" => subchunks.push(EnvelopeSubchunk::Flag(Flag::read_be(reader)?)),
                _ => {
                    let mut data: Vec<u8> = vec![0u8; header.size as usize];
                    reader.read_exact(&mut data)?;
                    subchunks.push(EnvelopeSubchunk::Unknown((header, data)));
                }
            }

            // Check that we read number of bytes stated in subchunk header
            let consumed = reader.stream_position()? - pos;
            if consumed != header.size as u64 {
                return Err(binrw::Error::Custom {
                    pos,
                    err: Box::new(ParseError::SubchunkBoundaryMismatch {
                        kind: header.kind.to_string(),
                        expected: header.size,
                        consumed,
                    })
                });
            }
        }

        Ok(Envelope{ index, kind, subchunks })
    }
}

impl BinWrite for Envelope {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
        ) -> BinResult<()> {
        self.index.write_be(writer)?;
        self.kind.write_be(writer)?;

        for subchunk in &self.subchunks {
            match subchunk {
                EnvelopeSubchunk::Pre(pre) => {
                    write_subchunk(writer, ID4::from_str("PRE ").unwrap(), pre)?
                }
                EnvelopeSubchunk::Post(post) => {
                    write_subchunk(writer, ID4::from_str("POST").unwrap(), post)?
                }
                EnvelopeSubchunk::Key(key) => {
                    write_subchunk(writer, ID4::from_str("KEY ").unwrap(), key)?
                }
                EnvelopeSubchunk::TangentIn(tani) => {
                    write_subchunk(writer, ID4::from_str("TANI").unwrap(), tani)?
                }
                EnvelopeSubchunk::TangentOut(tano) => {
                    write_subchunk(writer, ID4::from_str("TANO").unwrap(), tano)?
                }
                EnvelopeSubchunk::Flag(flag) => {
                    write_subchunk(writer, ID4::from_str("FLAG").unwrap(), flag)?
                }
                EnvelopeSubchunk::Unknown((header, data)) => {
                    write_subchunk(writer, header.kind, data)?
                }
            }
        }

        Ok(())
    }
}

#[derive(BinRead, BinWrite, Debug)]
pub struct ActionChannel {
    pub channel_index: VX,
    #[br(map = |mask: u16| ChannelDataMask::from_bits_retain(mask))]
    #[bw(map = |mask: &ChannelDataMask| mask.bits())]
    pub kind: ChannelDataMask,
    pub envelope_index: VX,
    #[br(args(kind))]
    pub variable: ChannelValue,
}

///
/// The CHNN sub-chunk contains information about a single channel's values for the preceding ITEM
/// sub-chunk. This is identical to the CHAN sub-chunk, but the channel is explicitly named
/// instead of using a lookup into the CHNM chunk's array.
///
#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct ActionNamedChannel {
    /// Name of the channel
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,

    /// Type of the channel
    #[br(map = |mask: u16| ChannelDataMask::from_bits_retain(mask))]
    #[bw(map = |mask: &ChannelDataMask| mask.bits())]
    pub kind: ChannelDataMask,

    /// Index of the envelope in the ENVL chunk's array, if applicable
    pub envelope_index: VX,

    /// Value of the channel. The datatype is determined by the kind field
    #[br(args(kind))]
    pub variable: ChannelValue,
}

///
/// The GRAD sub-chunk contains information about a single gradient channel's values for the
/// preceding ITEM sub-chunk.
///
#[derive(BinWrite, Debug)]
#[bw(big)]
pub struct ActionGradient {
    /// Index of the channel's name in the CHNM chunk's array
    pub channel_index: VX,

    /// Index of the envelope in the ENVL chunk's array, if applicable
    pub envelope_index: VX,

    pub flags: u32,

    /// Optional channel name.
    #[bw(align_after = 2)]
    pub name: Option<NullString>,

    #[bw(align_after = 2)]
    pub kind0: Option<NullString>,
    #[bw(align_after = 2)]
    pub kind1: Option<NullString>,
}

impl BinRead for ActionGradient {
    type Args<'a> = u16;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<ActionGradient> {
        let start = reader.stream_position()?;
        let channel_index = VX::read_be(reader)?;
        let envelope_index = VX::read_be(reader)?;
        let flags = u32::read_be(reader)?;

        let mut name = None;
        if reader.stream_position()? - start < size as u64 {
            name = Some(read_aligned_nullstring(reader)?);
        }

        let mut kind0 = None;
        if reader.stream_position()? - start < size as u64 {
            kind0 = Some(read_aligned_nullstring(reader)?);
        }

        let mut kind1 = None;
        if reader.stream_position()? - start < size as u64 {
            kind1 = Some(read_aligned_nullstring(reader)?);
        }

        Ok(ActionGradient {
            channel_index,
            envelope_index,
            flags,
            name,
            kind0,
            kind1,
        })
    }
}

#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct ActionString {
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,
    pub channel_index: VX,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub value: NullString,
}

#[derive(Debug)]
pub enum ActionSubchunk {
    Parent(u32),
    Item(u32),
    Channel(ActionChannel),
    NamedChannel(ActionNamedChannel),
    Gradient(ActionGradient),
    StringChannel(ActionString),
    Unknown((SubChunkHeader, Vec<u8>))
}

// Breaking with how other chunks have been done. I've made the fields more ergonomic I think.
#[derive(Debug)]
pub struct Action {
    pub name: NullString,
    pub kind: NullString,
    pub reference: u32,
    subchunks: Vec<ActionSubchunk>,
}

impl Action {
    pub fn parents(&self) -> impl Iterator<Item = &u32> {
        self.subchunks.iter().filter_map(|c| match c {
            ActionSubchunk::Parent(parent) => Some(parent),
            _ => None,
        })
    }

    pub fn items(&self) -> impl Iterator<Item = &u32> {
        self.subchunks.iter().filter_map(|c| match c {
            ActionSubchunk::Item(item) => Some(item),
            _ => None,
        })
    }
}

impl BinRead for Action {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Action> {
        let start = reader.stream_position()?;

        // Fixed fields,
        let name = read_aligned_nullstring(reader)?;
        let kind = read_aligned_nullstring(reader)?;
        let reference = u32::read_options(reader, endian, ())?;

        let mut subchunks: Vec<ActionSubchunk> = vec![];

        while reader.stream_position()? - start < size as u64 {
            let header = SubChunkHeader::read_be(reader)?;
            let pos = reader.stream_position()?;
            match header.kind.as_str() {
                "PRNT" => subchunks.push(ActionSubchunk::Parent(u32::read_be(reader)?)),
                "ITEM" => subchunks.push(ActionSubchunk::Item(u32::read_be(reader)?)),
                "CHAN" => subchunks.push(ActionSubchunk::Channel(ActionChannel::read_be(reader)?)),
                "CHNN" => subchunks.push(ActionSubchunk::NamedChannel(ActionNamedChannel::read_be(reader)?)),
                "GRAD" => subchunks.push(ActionSubchunk::Gradient(ActionGradient::read_be_args(reader, header.size)?)),
                "CHNS" => subchunks.push(ActionSubchunk::StringChannel(ActionString::read_be(reader)?)),
                _ => {
                    let mut data: Vec<u8> = vec![0u8;header.size as usize];
                    reader.read_exact(&mut data)?;
                    subchunks.push(ActionSubchunk::Unknown((header, data)));
                }
            }

            let consumed = reader.stream_position()? - pos;
            if consumed != header.size as u64 {
                return Err(binrw::Error::Custom {
                    pos,
                    err: Box::new(ParseError::SubchunkBoundaryMismatch {
                        kind: header.kind.to_string(),
                        expected: header.size,
                        consumed,
                    }),
                });
            }
        }

        Ok(Action {
            name,
            kind,
            reference,
            subchunks
        })
    }
}

impl BinWrite for Action {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        write_aligned_nullstring(writer, &self.name)?;
        write_aligned_nullstring(writer, &self.kind)?;

        self.reference.write_be(writer)?;

        for subchunk in &self.subchunks {
            match subchunk {
                ActionSubchunk::Parent(parent) => {
                    write_subchunk(writer, ID4::from_str("PRNT").unwrap(), parent)?;
                }
                ActionSubchunk::Item(item) => {
                    write_subchunk(writer, ID4::from_str("ITEM").unwrap(), item)?;
                }
                ActionSubchunk::Channel(chan) => {
                    write_subchunk(writer, ID4::from_str("CHAN").unwrap(), chan)?;
                }
                ActionSubchunk::NamedChannel(named) => {
                    write_subchunk(writer, ID4::from_str("CHNN").unwrap(), named)?;
                }
                ActionSubchunk::Gradient(grad) => {
                    write_subchunk(writer, ID4::from_str("GRAD").unwrap(), grad)?;
                }
                ActionSubchunk::StringChannel(string) => {
                    write_subchunk(writer, ID4::from_str("CHNS").unwrap(), string)?;
                }
                ActionSubchunk::Unknown((header, data)) => {
                    write_subchunk(writer, header.kind, data)?;
                }
            }
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChunkHeader;
    use binrw::BinWriterExt;
    use std::io::Cursor;

    #[test]
    fn test_parsing_envelope() {
        let mut reader = Cursor::new([
            0x45, 0x4e, 0x56, 0x4c, 0x00, 0x00, 0x00, 0x5e, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00,
            0x50, 0x52, 0x45, 0x20, 0x00, 0x02, 0x00, 0x01, 0x50, 0x4f, 0x53, 0x54, 0x00, 0x02,
            0x00, 0x01, 0x4b, 0x45, 0x59, 0x20, 0x00, 0x08, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00, 0x54, 0x41, 0x4e, 0x49, 0x00, 0x10, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x54, 0x41, 0x4e, 0x4f,
            0x00, 0x14, 0x00, 0x00, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x46, 0x4c, 0x41, 0x47, 0x00, 0x04,
            0x00, 0x00, 0x0f, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let envelope = Envelope::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(envelope.index, VX::U2(2));
        assert_eq!(envelope.kind, EnvelopeKind::Float);
        assert_eq!(envelope.subchunks.len(), 6);
        assert_eq!(envelope.pre(), Some(&Behaviour::Constant));
        assert_eq!(envelope.post(), Some(&Behaviour::Constant));
        assert_eq!(envelope.keys().next(), Some(&Key::new(0.0, 1.0)));
        assert_eq!(
            envelope.tangents_in().next(),
            Some(&TangentIn::new(Slope::Stepped, Weight::Manual, 0.0, 0.0, 1.0))
        );
        assert_eq!(
            envelope.tangents_out().next(),
            Some(&TangentOut::new(Break::empty(), Slope::Stepped, Weight::Manual, 0.0, 0.0, 0.0))
        );

        assert_eq!(reader.stream_position().unwrap(), (header.size + 8).into());

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&envelope).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn scene_action() {
        let mut reader = Cursor::new([
            0x41, 0x43, 0x54, 0x4e, 0x00, 0x00, 0x00, 0x1a, 0x73, 0x63, 0x65, 0x6e, 0x65, 0x00,
            0x73, 0x63, 0x65, 0x6e, 0x65, 0x00, 0x00, 0x00, 0x00, 0x01, 0x50, 0x52, 0x4e, 0x54,
            0x00, 0x04, 0x00, 0x00, 0x00, 0x02,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let action = Action::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(action.name, "scene".into());
        assert_eq!(action.kind, "scene".into());
        assert_eq!(action.reference, 1);
        assert_eq!(action.parents().next(), Some(&2));
        assert_eq!(action.items().count(), 0);

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        action.write_be(&mut writer).unwrap();
        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn action_with_item_and_channels() {
        // This is a fully synthetic test. Usually a file will contain three actions by default, and
        // the only really interesting one is 'setup' that is about 1188 bytes. Multiple items and
        // channels.
        let original = [
            0x41, 0x43, 0x54, 0x4e, 0x00, 0x00, 0x00, 0x28, 0x74, 0x65, 0x73, 0x74, 0x00, 0x00,
            0x61, 0x6e, 0x69, 0x00, 0x00, 0x00, 0x00, 0x03, 0x49, 0x54, 0x45, 0x4d, 0x00, 0x04,
            0x00, 0x00, 0x00, 0x05, 0x43, 0x48, 0x41, 0x4e, 0x00, 0x0a, 0x00, 0x01, 0x00, 0x02,
            0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
        ];

        let mut reader = Cursor::new(original);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let action = Action::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(action.name, "test".into());
        assert_eq!(action.kind, "ani".into());
        assert_eq!(action.reference, 3);
        assert_eq!(action.parents().count(), 0);
        assert_eq!(action.items().find(|item| *item == &5), Some(&5));

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        action.write_be(&mut writer).unwrap();
        assert_eq!(writer.into_inner(), original);
    }

    #[test]
    fn float_action_channel() {
        let mut reader = Cursor::new([
            0x43, 0x48, 0x41, 0x4e, 0x00, 0x0a, 0x01, 0xa5, 0x00, 0x02, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        let channel = ActionChannel::read_be(&mut reader).unwrap();

        assert_eq!(channel.channel_index, VX::U2(421));
        assert_eq!(channel.kind, ChannelDataMask::FLOAT);
        assert_eq!(channel.envelope_index, VX::U2(0));
        assert_eq!(channel.variable, ChannelValue::Float(1.0));

        assert_eq!(reader.stream_position().unwrap(), (header.size + 6).into());
    }

    #[test]
    fn string_action_channel() {
        let mut reader = Cursor::new([
            0x43, 0x48, 0x41, 0x4e, 0x00, 0x0e, 0x01, 0xd9, 0x00, 0x03, 0x00, 0x00, 0x66, 0x72,
            0x61, 0x6d, 0x65, 0x73, 0x00, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        let chan = ActionChannel::read_be(&mut reader).unwrap();

        assert_eq!(chan.channel_index, VX::U2(473));
        assert_eq!(chan.kind, ChannelDataMask::STRING);
        assert_eq!(chan.envelope_index, VX::U2(0));
        assert_eq!(chan.variable, ChannelValue::String("frames".into()));

        assert_eq!(reader.stream_position().unwrap(), (header.size + 6).into());

        let mut writer = Cursor::new(vec![]);

        writer.write_be(&header).unwrap();
        writer.write_be(&chan).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn nameless_action_gradient() {
        let mut reader = Cursor::new([
            0x47, 0x52, 0x41, 0x44, 0x00, 0x08, 0x01, 0x56, 0x00, 0x08, 0x00, 0x00, 0x00, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        let channel = ActionGradient::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(channel.channel_index, VX::U2(342));
        assert_eq!(channel.envelope_index, VX::U2(8));
        assert_eq!(channel.flags, 0);
        assert_eq!(channel.name, None);

        assert_eq!(reader.stream_position().unwrap(), (header.size + 6).into());

        let mut writer = Cursor::new(vec![]);

        writer.write_be(&header).unwrap();
        writer.write_be(&channel).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn named_action_gradient() {
        let mut reader = Cursor::new([
            0x47, 0x52, 0x41, 0x44, 0x00, 0x16, 0x00, 0x00, 0x00, 0x3a, 0x00, 0x00, 0x00, 0x00,
            0x4d, 0x79, 0x47, 0x72, 0x61, 0x64, 0x69, 0x65, 0x6e, 0x74, 0x2e, 0x42, 0x00, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        let channel = ActionGradient::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(channel.channel_index, VX::U2(0));
        assert_eq!(channel.envelope_index, VX::U2(58));
        assert_eq!(channel.flags, 0);
        assert_eq!(channel.name, Some("MyGradient.B".into()));

        assert_eq!(reader.stream_position().unwrap(), (header.size + 6).into());

        let mut writer = Cursor::new(vec![]);

        writer.write_be(&header).unwrap();
        writer.write_be(&channel).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn curve_item_action_gradient() {
        let mut reader = Cursor::new([
            0x47, 0x52, 0x41, 0x44, 0x00, 0x16, 0x01, 0x23, 0x00, 0x14, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x66, 0x6c, 0x6f, 0x61, 0x74, 0x00, 0x66, 0x6c, 0x6f, 0x61, 0x74, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        let channel = ActionGradient::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(channel.channel_index, VX::U2(291));
        assert_eq!(channel.envelope_index, VX::U2(20));
        assert_eq!(channel.flags, 0);
        assert_eq!(channel.name, Some("".into()));
        // Items which points to a layer with curves seem to be the only ones that have the extra
        // two NullString fields. And so far they have always contained "float"
        assert_eq!(channel.kind0, Some("float".into()));
        assert_eq!(channel.kind1, Some("float".into()));

        assert_eq!(reader.stream_position().unwrap(), (header.size + 6).into());

        let mut writer = Cursor::new(vec![]);

        writer.write_be(&header).unwrap();
        writer.write_be(&channel).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }
}
