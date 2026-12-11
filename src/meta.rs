//! Meta chunks parsing.
//!
//! Chunks that are found at the start of a file with information of which version and application,
//! encoding used for strings. Preview image and information about references. Tags and Channel
//! names, storing information such as material names, and names for channels used to save on space.
//!
//! This module provides structures for parsing the corresponding IFF chunks:
//! `PRVW`, `DESC`, `VRSN`, `APPV`, `IASS`, `SUBS`, `XREF`, `TAGS`, `CHNM`, `AANI`
use crate::primitives::{ID4, SubChunkHeader};
use crate::utils::{read_aligned_nullstring, write_aligned_nullstring, write_subchunk};
use binrw::{BinRead, BinResult, BinWrite, Endian, NullString};
use bitflags::bitflags;
use std::fmt;
use std::io::{Read, Seek, Write};
use std::str::FromStr;

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big)]
#[bw(big)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub application: NullString,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{} {}", self.major, self.minor, self.application)
    }
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big)]
#[bw(big)]
pub struct ApplicationVersion {
    pub base: u32,
    pub major: u32,
    pub minor: u32,
    pub build: u32,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub application: NullString,
}

impl fmt::Display for ApplicationVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}.{}.{} - {} {}",
            self.base, self.major, self.minor, self.build, self.application
        )
    }
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big, repr = u32)]
#[bw(big, repr = u32)]
pub enum Encoding {
    Default = 0,
    Ansi = 1,
    Utf8 = 2,
    ShiftJis = 3,
    EucJp = 4,
    EucKr = 5,
    Gb2312 = 6,
    Big5 = 7,
}

impl fmt::Display for Encoding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let s = match self {
            Encoding::Default => "default",
            Encoding::Ansi => "ANSI",
            Encoding::Utf8 => "UTF-8",
            Encoding::ShiftJis => "Shift JIS",
            Encoding::EucJp => "EUC-JP",
            Encoding::EucKr => "EUC-KR",
            Encoding::Gb2312 => "GB2312",
            Encoding::Big5 => "Big5",
        };
        write!(f, "{}", s)
    }
}

#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct Description {
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub kind: NullString,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub description: NullString,
}

/// Preview image for the scene, can be stored either from 3D View, or latest render in Modo on the
/// scene item.
#[derive(BinRead, BinWrite, Debug)]
#[br(import(size: u32), assert(size > (12 + 68)))]
#[bw(big)]
pub struct Preview {
    pub width: u16,
    pub height: u16,
    /// Image pixel format
    pub kind: u32,
    /// Flags, 1 = PNG, Not tested, but think 0 means it's raw byte image, see LWO spec
    pub flags: u32,
    #[br(count = size - 12)]
    pub data: Vec<u8>,
}

// Clips are apparently IASS
#[derive(Debug, BinRead, BinWrite, PartialEq)]
pub struct Flat {
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,

    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub source: NullString,

    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub kind: NullString,

    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub subkind: NullString,

    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub path: NullString,
}

#[derive(Debug)]
pub enum IncludeAsSubsceneSubchunk {
    Reference(SubsceneReference),
    Clip(Flat),
    Unknown((SubChunkHeader, Vec<u8>))
}

#[derive(Debug)]
pub struct IncludeAsSubscene {
    subchunks: Vec<IncludeAsSubsceneSubchunk>,
}

impl IncludeAsSubscene {
    pub fn references(&self) -> impl Iterator<Item = &SubsceneReference> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            IncludeAsSubsceneSubchunk::Reference(reference) => Some(reference),
            _ => None,
        })
    }

    pub fn clips(&self) -> impl Iterator<Item = &Flat> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            IncludeAsSubsceneSubchunk::Clip(clip) => Some(clip),
            _ => None,
        })
    }
}

impl BinRead for IncludeAsSubscene {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let start = reader.stream_position()?;
        let mut subchunks = vec![];

        while reader.stream_position()? - start < size as u64 {
            let header = SubChunkHeader::read_be(reader)?;
            match header.kind.as_str() {
                "XREF" => subchunks.push(IncludeAsSubsceneSubchunk::Reference(SubsceneReference::read_be(reader)?)),
                "FLAT" => subchunks.push(IncludeAsSubsceneSubchunk::Clip(Flat::read_be(reader)?)),
                _ => {
                    let mut data: Vec<u8> = vec![0u8; header.size as usize];
                    reader.read_exact(&mut data)?;
                    subchunks.push(IncludeAsSubsceneSubchunk::Unknown((header, data)));
                }
            }
        }

        Ok(IncludeAsSubscene { subchunks })
    }
}

impl BinWrite for IncludeAsSubscene {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        for subchunk in &self.subchunks {
            match subchunk {
                IncludeAsSubsceneSubchunk::Reference(reference) => {
                    write_subchunk(writer, ID4::from_str("XREF").unwrap(), &reference)?
                }
                IncludeAsSubsceneSubchunk::Clip(clip) => {
                    write_subchunk(writer, ID4::from_str("FLAT").unwrap(), &clip)?
                }
                IncludeAsSubsceneSubchunk::Unknown((header, data)) => {
                    write_subchunk(writer, header.kind, data)?
                }
            }
        }
        Ok(())
    }
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
pub struct SubsceneReference {
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub path: NullString,
}

/// SceneTag `STAG`
#[derive(Debug, BinRead, BinWrite)]
pub struct SceneTag {
    kind: ID4,

    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    path: NullString,
}

#[derive(Debug)]
pub enum SubsceneSubchunk {
    ItemReference(ItemReference),
    Unknown((SubChunkHeader, Vec<u8>)),
}

#[derive(Debug)]
pub struct Subscene {
    pub path: NullString,
    pub name: NullString,
    subchunks: Vec<SubsceneSubchunk>,
}

impl Subscene {
    pub fn item_references(&self) -> impl Iterator<Item = &ItemReference> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            SubsceneSubchunk::ItemReference(reference) => Some(reference),
            _ => None,
        })
    }
}

impl BinRead for Subscene {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let start = reader.stream_position()?;
        let path = read_aligned_nullstring(reader)?;
        let name = read_aligned_nullstring(reader)?;
        let mut subchunks = vec![];
        while reader.stream_position()? - start < size as u64 {
            let header = SubChunkHeader::read_be(reader)?;
            if header.kind == "IREF" {
                subchunks.push(SubsceneSubchunk::ItemReference(ItemReference::read_be(reader)?));
            } else {
                let mut data: Vec<u8> = vec![0u8; header.size as usize];
                reader.read_exact(&mut data)?;
                subchunks.push(SubsceneSubchunk::Unknown((header, data)));
            }
        }
        Ok(Subscene {
            path,
            name,
            subchunks,
        })
    }
}

impl BinWrite for Subscene {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        write_aligned_nullstring(writer, &self.path)?;
        write_aligned_nullstring(writer, &self.name)?;
        for subchunk in &self.subchunks {
            match subchunk {
                SubsceneSubchunk::ItemReference(reference) => {
                    write_subchunk(writer, ID4::from_str("IREF").unwrap(), reference)?
                }
                SubsceneSubchunk::Unknown((header, data)) => {
                    write_subchunk(writer, header.kind, data)?
                }
            }
        }
        Ok(())
    }
}

#[derive(BinRead, BinWrite, Debug)]
pub struct ItemReference {
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub ident: NullString,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub kind: NullString,
}

/// XREF Chunk
#[derive(Debug)]
pub struct Reference {
    /// SUBS chunk index,
    pub subscene_index: u32,

    /// Subscene name,
    pub subscene_name: NullString,

    pub item_deletion: ItemDeletion,

    pub reference_manager: ReferenceManager,
}

impl BinRead for Reference {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        _size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let subscene_index = u32::read_be(reader)?;
        let subscene_name = read_aligned_nullstring(reader)?;

        let idel_header = SubChunkHeader::read_be(reader)?;
        let item_deletion = ItemDeletion::read_be_args(reader, (idel_header.size / 4,))?;

        let _xman_header = SubChunkHeader::read_be(reader)?;
        let reference_manager = ReferenceManager::read_be(reader)?;

        Ok(Reference {
            subscene_index,
            subscene_name,
            item_deletion,
            reference_manager,
        })
    }
}

impl BinWrite for Reference {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        self.subscene_index.write_be(writer)?;
        write_aligned_nullstring(writer, &self.subscene_name)?;
        write_subchunk(writer, ID4::from_str("IDEL").unwrap(), &self.item_deletion)?;
        write_subchunk(
            writer,
            ID4::from_str("XMAN").unwrap(),
            &self.reference_manager,
        )?;
        Ok(())
    }
}

/// Subchunk IDEL for XREF
#[derive(BinRead, BinWrite, Debug)]
#[br(big, import(count: u16))]
#[bw(big)]
pub struct ItemDeletion(#[br(count = count)] pub Vec<u32>);

/// Subchunk XMAN for XREF
#[derive(BinWrite, Debug)]
pub struct ReferenceManager {
    pub mode: u32,
    #[bw(map = |x: &ImportFlags| x.bits())]
    pub flag: ImportFlags,
}

impl BinRead for ReferenceManager {
    type Args<'a> = ();

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<Self> {
        let mode = u32::read_be(reader)?;
        let position = reader.stream_position()?;
        let flag = match mode {
            2 => ImportFlags::from_bits_retain(u32::read_be(reader)?),
            3 => {
                let mut buf = [0u8; 6];
                reader.read_exact(&mut buf)?;
                let bits = ((buf[0] != 0) as u32)
                    | (((buf[1] != 0) as u32) << 1)
                    | (((buf[2] != 0) as u32) << 2)
                    | (((buf[3] != 0) as u32) << 3)
                    | (((buf[4] != 0) as u32) << 4);
                ImportFlags::from_bits_retain(bits)
            }
            _ => {
                return Err(binrw::Error::Custom {
                    pos: position,
                    err: Box::new(crate::ParseError::InvalidXManMode { mode }),
                });
            }
        };
        Ok(ReferenceManager { mode, flag })
    }
}

bitflags! {
    /// Flag for XMAN subchunk in XREF
    #[derive(Debug)]
    pub struct ImportFlags: u32 {
        const GraphTag = 0x1;
        const Action = 0x2;
        const Name = 0x4;
        const Select = 0x8;
        const Remove = 0x10;
    }
}

/// Item Tags (`TAGS`)
///
/// List of string tags that can be associated with PTAG in layers, like material names
#[derive(Debug, PartialEq, Eq)]
pub struct ItemTags(pub Vec<NullString>);

impl ItemTags {
    pub fn as_slice(&self) -> &[NullString] {
        &self.0
    }
    pub fn iter(&self) -> impl Iterator<Item = &NullString> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl BinRead for ItemTags {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let mut buf: Vec<u8> = vec![0u8; size as usize];
        reader.read_exact(&mut buf)?;

        let tags: Vec<NullString> = buf
            .split(|&c| c == 0u8)
            .filter(|s| !s.is_empty())
            .map(|s| NullString(s.to_vec()))
            .collect();

        Ok(ItemTags(tags))
    }
}

impl BinWrite for ItemTags {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        for tag in &self.0 {
            write_aligned_nullstring(writer, tag)?;
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct ChannelNames {
    pub count: u32,
    pub names: Vec<NullString>,
}

impl BinRead for ChannelNames {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let count = u32::read_be(reader)?;
        let mut buf: Vec<u8> = vec![0u8; (size - 4) as usize];
        reader.read_exact(&mut buf)?;

        let names: Vec<NullString> = buf
            .split(|&c| c == 0u8)
            .filter(|s| !s.is_empty())
            .map(|s| NullString(s.to_vec()))
            .collect();

        Ok(ChannelNames { count, names })
    }
}

impl BinWrite for ChannelNames {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        (self.names.len() as u32).write_be(writer)?;
        for name in &self.names {
            write_aligned_nullstring(writer, name)?;
        }
        Ok(())
    }
}

#[derive(BinRead, Debug)]
#[br(big)]
pub struct Parent {
    #[br(align_after = 2)]
    pub name: NullString,
    pub num: u32, // todo: better name for field, is it a ref? index into another list of chunks?
}

#[derive(Debug)]
pub enum AudioSubchunk {
    Item(u32),
    Settings(AudioSettings),
    Unknown((SubChunkHeader, Vec<u8>)),
}

/// Audio (`AANI`)
///
/// Configuration for audio playback within the scene.
///
/// Modo does not embed audio files in the scene but links to them.
#[derive(Debug)]
pub struct Audio {
    subchunks: Vec<AudioSubchunk>,
}

impl Audio {
    pub fn item(&self) -> Option<u32> {
        self.subchunks.iter().find_map(|chunk| match chunk {
            AudioSubchunk::Item(item) => Some(*item),
            _ => None
        })
    }
    pub fn settings(&self) -> impl Iterator<Item = &AudioSettings> {
        self.subchunks.iter().filter_map(|chunk| match chunk {
            AudioSubchunk::Settings(settings) => Some(settings),
            _ => None
        })
    }
}

impl BinRead for Audio {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: binrw::Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let start = reader.stream_position()?;
        let mut subchunks = vec![];

        while reader.stream_position()? - start < size as u64 {
            let header = SubChunkHeader::read_be(reader)?;
            match header.kind.as_str() {
                "AAIT" => subchunks.push(AudioSubchunk::Item(u32::read_be(reader)?)),
                "AASE" => subchunks.push(AudioSubchunk::Settings(AudioSettings::read_be(reader)?)),
                _ => {
                    let mut data: Vec<u8> = vec![0u8;header.size as usize];
                    reader.read_exact(&mut data)?;
                    subchunks.push(AudioSubchunk::Unknown((header, data)));
                }
            }
        }

        Ok(Audio { subchunks })
    }
}

impl BinWrite for Audio {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        for subchunk in &self.subchunks {
            match subchunk {
                AudioSubchunk::Item(item) => {
                    write_subchunk(writer, ID4::from_str("AAIT").unwrap(), item)?;
                }
                AudioSubchunk::Settings(settings) => {
                    write_subchunk(writer, ID4::from_str("AASE").unwrap(), settings)?;
                }
                AudioSubchunk::Unknown((header, data)) => {
                    write_subchunk(writer, header.kind, data)?;
                }
            }
        }
        Ok(())
    }
}

/// Audio Settings (`AASE`)
///
/// Settings for audio playback synchronization and behavior. Subchunk of Audio.
#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(big)]
#[bw(big)]
pub struct AudioSettings {
    /// Whether the audio plays repeatedly if it is shorter than the scene's
    /// start and end times.
    pub r#loop: u16,
    /// Whether audio playback is suspended.
    pub mute: u16,
    /// Whether the audio plays back when manually scrubbing the Timeline.
    pub scrub: u16,
    /// The frame on the Timeline where the audio file begins to play back.
    pub start: f32,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChunkHeader;
    use crate::utils::write_chunk;
    use binrw::BinWriterExt;
    use std::io::Cursor;

    #[test]
    fn version() {
        let mut reader = Cursor::new([
            0x56, 0x52, 0x53, 0x4e, 0x00, 0x00, 0x00, 0x22, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00,
            0x00, 0x00, 0x6e, 0x65, 0x78, 0x75, 0x73, 0x20, 0x32, 0x30, 0x30, 0x30, 0x20, 0x62,
            0x79, 0x20, 0x54, 0x68, 0x65, 0x20, 0x46, 0x6f, 0x75, 0x6e, 0x64, 0x72, 0x79, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "VRSN");

        let version = Version::read_be(&mut reader).unwrap();
        assert_eq!(
            version,
            Version {
                major: 16,
                minor: 0,
                application: "nexus 2000 by The Foundry".into(),
            }
        );

        assert_eq!(reader.stream_position().unwrap(), 42);

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&version).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn version_701() {
        // Chunk copied from example scenes in: 
        // https://learn.foundry.com/course/3128/view/modo-essentials
        //
        // The following files contained this VRSN chunk;
        // - ./Bonus/Scenes/ME_GearBelt_Vaughan.lxo
        // - ./Bonus/Scenes/ME_IrisDoor_Vaughan.lxo
        // - ./Bonus/Scenes/ME_ToyRig_Vaughan.lxo
        // 
        // Note: files with this version do not contain an APPV chunk
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x56, 0x52, 0x53, 0x4e, 0x00, 0x00, 0x00, 0x1e, 0x00, 0x00, 0x00, 0x04,
            0x00, 0x00, 0x00, 0x00, 0x6d, 0x6f, 0x64, 0x6f, 0x20, 0x37, 0x30, 0x31,
            0x20, 0x62, 0x79, 0x20, 0x4c, 0x75, 0x78, 0x6f, 0x6c, 0x6f, 0x67, 0x79,
            0x00, 0x00
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "VRSN");
        assert_eq!(header.size, 30u32);

        let version = Version::read_be(&mut reader).unwrap();
        assert_eq!(
            version,
            Version {
                major: 4,
                minor: 0,
                application: "modo 701 by Luxology".into(),
            }
        );

        // Check we consumed all bytes in chunk
        assert_eq!(reader.position(), 8 + header.size as u64);

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&version).unwrap();

        // Check bytes roundtrip
        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn version_902_sp3() {
        // Fixture created from a default empty scene made in Modo 902 SP3
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x56, 0x52, 0x53, 0x4e, 0x00, 0x00, 0x00, 0x20, 0x00, 0x00, 0x00, 0x04,
            0x00, 0x00, 0x00, 0x00, 0x6e, 0x65, 0x78, 0x75, 0x73, 0x20, 0x39, 0x20,
            0x62, 0x79, 0x20, 0x54, 0x68, 0x65, 0x20, 0x46, 0x6f, 0x75, 0x6e, 0x64,
            0x72, 0x79, 0x00, 0x00
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "VRSN");
        assert_eq!(header.size, 32u32);

        let version = Version::read_be(&mut reader).unwrap();
        assert_eq!(
            version,
            Version {
                major: 4,
                minor: 0,
                application: "nexus 9 by The Foundry".into(),
            }
        );

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&version).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn application_version() {
        let mut reader = Cursor::new([
            0x41, 0x50, 0x50, 0x56, 0x00, 0x00, 0x00, 0x1c, 0x00, 0x00, 0x07, 0xd0, 0x00, 0x00,
            0x07, 0xd0, 0x00, 0x00, 0x00, 0x00, 0x00, 0x0a, 0x17, 0xc6, 0x4d, 0x6f, 0x64, 0x6f,
            0x20, 0x31, 0x36, 0x2e, 0x30, 0x76, 0x31, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "APPV");

        let application_version = ApplicationVersion::read_be(&mut reader).unwrap();
        assert_eq!(
            application_version,
            ApplicationVersion {
                base: 2000,
                major: 2000,
                minor: 0,
                build: 661446,
                application: "Modo 16.0v1".into(),
            }
        );

        assert_eq!(reader.stream_position().unwrap(), 36);

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&application_version).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn application_version_902_sp3() {
        // Fixture created from a default empty scene made in Modo 902 SP3
        // I think it's around here APPV first was introduces as 701 does
        // not have this chunk.
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x41, 0x50, 0x50, 0x56, 0x00, 0x00, 0x00, 0x18, 0x00, 0x00, 0x00, 0x09,
            0x00, 0x00, 0x03, 0x84, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0xa8, 0x3c,
            0x6e, 0x65, 0x78, 0x75, 0x73, 0x20, 0x39, 0x00
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "APPV");
        assert_eq!(header.size, 24u32);

        let application_version = ApplicationVersion::read_be(&mut reader).unwrap();
        assert_eq!(
            application_version,
            ApplicationVersion {
                base: 9u32,
                major: 900u32,
                minor: 0,
                build: 108604,
                application: "nexus 9".into(),
            }
        );

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&application_version).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn encoding_utf8() {
        let mut reader = Cursor::new([
            0x45, 0x4e, 0x43, 0x4f, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x02,
        ]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "ENCO");
        assert_eq!(header.size, 4);

        let encoding = Encoding::read_be(&mut reader).unwrap();
        assert_eq!(encoding, Encoding::Utf8);

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&encoding).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn invalid_encoding() {
        let mut reader = Cursor::new([
            0x45, 0x4e, 0x43, 0x4f, 0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x0c, 0x02,
        ]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "ENCO");
        assert_eq!(header.size, 4);

        let result = Encoding::read_be(&mut reader);
        assert!(result.is_err());
    }

    #[test]
    fn description() {
        let mut reader = Cursor::new([
            0x44, 0x45, 0x53, 0x43, 0x00, 0x00, 0x00, 0x0a, 0x6c, 0x6f, 0x63, 0x61, 0x74, 0x6f,
            0x72, 0x00, 0x00, 0x00,
        ]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let desc = Description::read_be(&mut reader).unwrap();

        assert_eq!(desc.kind, "locator".into());
        assert!(desc.description.is_empty());

        assert_eq!(reader.stream_position().unwrap(), 18);

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&desc).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn empty_include_as_subscene() {
        let mut reader = Cursor::new([0x49, 0x41, 0x53, 0x53, 0x00, 0x00, 0x00, 0x00]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let include_as_subscene =
            IncludeAsSubscene::read_be_args(&mut reader, header.size).unwrap();
        assert_eq!(include_as_subscene.references().next(), None);
    }

    #[test]
    fn include_as_subscene_with_one_reference() {
        let mut reader = Cursor::new([
            0x49, 0x41, 0x53, 0x53, 0x00, 0x00, 0x00, 0x30, 0x58, 0x52, 0x45, 0x46, 0x00, 0x2a,
            0x6d, 0x79, 0x5f, 0x73, 0x63, 0x65, 0x6e, 0x65, 0x00, 0x00, 0x44, 0x3a, 0x5c, 0x70,
            0x72, 0x6f, 0x6a, 0x65, 0x63, 0x74, 0x5c, 0x73, 0x63, 0x65, 0x6e, 0x65, 0x73, 0x5c,
            0x6d, 0x79, 0x5f, 0x73, 0x63, 0x65, 0x6e, 0x65, 0x2e, 0x6c, 0x78, 0x6f, 0x00, 0x00,
        ]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let include_as_subscene =
            IncludeAsSubscene::read_be_args(&mut reader, header.size).unwrap();
        assert_eq!(include_as_subscene.references().count(), 1);
        assert_eq!(
            include_as_subscene.references().next().unwrap(),
            &SubsceneReference {
                name: "my_scene".into(),
                path: "D:\\project\\scenes\\my_scene.lxo".into()
            }
        );
    }

    #[test]
    fn default_material_and_part_item_tags() {
        // A newly made lxo scene will likely contain at least two tags, one for the default
        // material (MATR) and one for the default selection set (PART)
        let mut reader = Cursor::new([
            0x54, 0x41, 0x47, 0x53, 0x00, 0x00, 0x00, 0x10, 0x44, 0x65, 0x66, 0x61, 0x75, 0x6c,
            0x74, 0x00, 0x44, 0x65, 0x66, 0x61, 0x75, 0x6c, 0x74, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let itags = ItemTags::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(
            itags.as_slice(),
            vec![NullString("Default".into()), NullString("Default".into())]
        );

        let mut writer = Cursor::new(vec![]);
        write_chunk(&mut writer, ID4::from_str("TAGS").unwrap(), &itags).unwrap();
    }

    #[test]
    fn item_reference() {
        let mut reader = Cursor::new([
            0x49, 0x52, 0x45, 0x46, 0x00, 0x32, 0x72, 0x65, 0x6e, 0x64, 0x65, 0x72, 0x4f, 0x75,
            0x74, 0x70, 0x75, 0x74, 0x30, 0x32, 0x35, 0x00, 0x46, 0x69, 0x6e, 0x61, 0x6c, 0x20,
            0x43, 0x6f, 0x6c, 0x6f, 0x72, 0x20, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x00, 0x00,
            0x72, 0x65, 0x6e, 0x64, 0x65, 0x72, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x00, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "IREF");
        assert_eq!(header.size, 50);

        let iref = ItemReference::read_be(&mut reader).unwrap();

        assert_eq!(iref.ident, "renderOutput025".into());
        assert_eq!(iref.name, "Final Color Output".into());
        assert_eq!(iref.kind, "renderOutput".into());
    }

    #[test]
    fn parent() {
        let mut reader = Cursor::new([
            0x50, 0x52, 0x4e, 0x54, 0x00, 0x00, 0x00, 0x0c, 0x28, 0x6e, 0x6f, 0x6e, 0x65, 0x29,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]);
        let _ = ChunkHeader::read_be(&mut reader).unwrap();
        let parent = Parent::read_be(&mut reader).unwrap();

        assert_eq!(parent.name, "(none)".into());
        assert_eq!(parent.num, 0);

        assert_eq!(reader.stream_position().unwrap(), 20);
    }

    #[test]
    fn clip() {
        let mut reader = Cursor::new([
            0x49, 0x41, 0x53, 0x53, 0x00, 0x00, 0x00, 0x64, 0x46, 0x4c, 0x41, 0x54, 0x00, 0x5e,
            0x55, 0x6e, 0x74, 0x69, 0x74, 0x6c, 0x65, 0x64, 0x3a, 0x76, 0x69, 0x64, 0x65, 0x6f,
            0x53, 0x74, 0x69, 0x6c, 0x6c, 0x30, 0x30, 0x31, 0x00, 0x00, 0x66, 0x69, 0x6c, 0x65,
            0x6e, 0x61, 0x6d, 0x65, 0x00, 0x00, 0x76, 0x69, 0x64, 0x65, 0x6f, 0x53, 0x74, 0x69,
            0x6c, 0x6c, 0x00, 0x00, 0x69, 0x6d, 0x61, 0x67, 0x65, 0x00, 0x43, 0x3a, 0x5c, 0x55,
            0x73, 0x65, 0x72, 0x73, 0x5c, 0x76, 0x61, 0x6c, 0x65, 0x6e, 0x74, 0x69, 0x6e, 0x61,
            0x5c, 0x44, 0x6f, 0x63, 0x75, 0x6d, 0x65, 0x6e, 0x74, 0x73, 0x5c, 0x55, 0x6e, 0x74,
            0x69, 0x74, 0x6c, 0x65, 0x64, 0x2e, 0x74, 0x67, 0x61, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let iass = IncludeAsSubscene::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(iass.clips().count(), 1);
        assert_eq!(
            iass.clips().next().unwrap(),
            &Flat {
                name: "Untitled:videoStill001".into(),
                source: "filename".into(),
                kind: "videoStill".into(),
                subkind: "image".into(),
                path: "C:\\Users\\valentina\\Documents\\Untitled.tga".into()
            }
        );

        assert_eq!(reader.stream_position().unwrap(), 108);

        let mut writer = Cursor::new(vec![]);
        write_chunk(&mut writer, ID4::from_str("IASS").unwrap(), &iass).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn subscene() {
        let mut reader = Cursor::new([
            0x53, 0x55, 0x42, 0x53, 0x00, 0x00, 0x01, 0x70, 0x44, 0x6f, 0x77, 0x6e, 0x6c, 0x6f,
            0x61, 0x64, 0x73, 0x2f, 0x61, 0x61, 0x61, 0x2e, 0x6c, 0x78, 0x6f, 0x00, 0x6d, 0x65,
            0x73, 0x68, 0x00, 0x00, 0x49, 0x52, 0x45, 0x46, 0x00, 0x16, 0x73, 0x63, 0x65, 0x6e,
            0x65, 0x30, 0x30, 0x31, 0x00, 0x00, 0x53, 0x63, 0x65, 0x6e, 0x65, 0x00, 0x73, 0x63,
            0x65, 0x6e, 0x65, 0x00, 0x49, 0x52, 0x45, 0x46, 0x00, 0x26, 0x73, 0x68, 0x61, 0x64,
            0x65, 0x72, 0x46, 0x6f, 0x6c, 0x64, 0x65, 0x72, 0x30, 0x30, 0x38, 0x00, 0x4c, 0x69,
            0x67, 0x68, 0x74, 0x73, 0x00, 0x00, 0x73, 0x68, 0x61, 0x64, 0x65, 0x72, 0x46, 0x6f,
            0x6c, 0x64, 0x65, 0x72, 0x00, 0x00, 0x49, 0x52, 0x45, 0x46, 0x00, 0x2c, 0x73, 0x68,
            0x61, 0x64, 0x65, 0x72, 0x46, 0x6f, 0x6c, 0x64, 0x65, 0x72, 0x30, 0x30, 0x39, 0x00,
            0x45, 0x6e, 0x76, 0x69, 0x72, 0x6f, 0x6e, 0x6d, 0x65, 0x6e, 0x74, 0x73, 0x00, 0x00,
            0x73, 0x68, 0x61, 0x64, 0x65, 0x72, 0x46, 0x6f, 0x6c, 0x64, 0x65, 0x72, 0x00, 0x00,
            0x49, 0x52, 0x45, 0x46, 0x00, 0x1a, 0x63, 0x61, 0x6d, 0x65, 0x72, 0x61, 0x30, 0x30,
            0x33, 0x00, 0x43, 0x61, 0x6d, 0x65, 0x72, 0x61, 0x00, 0x00, 0x63, 0x61, 0x6d, 0x65,
            0x72, 0x61, 0x00, 0x00, 0x49, 0x52, 0x45, 0x46, 0x00, 0x2c, 0x72, 0x65, 0x6e, 0x64,
            0x65, 0x72, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x30, 0x32, 0x31, 0x00, 0x41, 0x6c,
            0x70, 0x68, 0x61, 0x20, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x00, 0x00, 0x72, 0x65,
            0x6e, 0x64, 0x65, 0x72, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x00, 0x00, 0x49, 0x52,
            0x45, 0x46, 0x00, 0x32, 0x72, 0x65, 0x6e, 0x64, 0x65, 0x72, 0x4f, 0x75, 0x74, 0x70,
            0x75, 0x74, 0x30, 0x32, 0x30, 0x00, 0x46, 0x69, 0x6e, 0x61, 0x6c, 0x20, 0x43, 0x6f,
            0x6c, 0x6f, 0x72, 0x20, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x00, 0x00, 0x72, 0x65,
            0x6e, 0x64, 0x65, 0x72, 0x4f, 0x75, 0x74, 0x70, 0x75, 0x74, 0x00, 0x00, 0x49, 0x52,
            0x45, 0x46, 0x00, 0x26, 0x73, 0x68, 0x61, 0x64, 0x65, 0x72, 0x46, 0x6f, 0x6c, 0x64,
            0x65, 0x72, 0x30, 0x31, 0x31, 0x00, 0x4c, 0x69, 0x62, 0x72, 0x61, 0x72, 0x79, 0x00,
            0x73, 0x68, 0x61, 0x64, 0x65, 0x72, 0x46, 0x6f, 0x6c, 0x64, 0x65, 0x72, 0x00, 0x00,
            0x49, 0x52, 0x45, 0x46, 0x00, 0x22, 0x70, 0x6f, 0x6c, 0x79, 0x52, 0x65, 0x6e, 0x64,
            0x65, 0x72, 0x30, 0x30, 0x36, 0x00, 0x52, 0x65, 0x6e, 0x64, 0x65, 0x72, 0x00, 0x00,
            0x70, 0x6f, 0x6c, 0x79, 0x52, 0x65, 0x6e, 0x64, 0x65, 0x72, 0x00, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let subscene = Subscene::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(subscene.path, "Downloads/aaa.lxo".into());
        assert_eq!(subscene.name, "mesh".into());
        assert_eq!(subscene.item_references().count(), 8);
    }

    #[test]
    fn reference_manager() {
        let mut reader = Cursor::new([
            0x58, 0x4d, 0x41, 0x4e, 0x00, 0x09, 0x00, 0x00, 0x00, 0x03, 0x01, 0x01, 0x00, 0x01,
            0x00, 0x00,
        ]);

        let header = SubChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "XMAN");
        // This does not include the padding byte it seem
        assert_eq!(header.size, 9);

        let xman = ReferenceManager::read_be(&mut reader).unwrap();

        assert_eq!(xman.mode, 3);
        assert!(
            xman.flag
                .contains(ImportFlags::GraphTag | ImportFlags::Action | ImportFlags::Select)
        );
    }
}
