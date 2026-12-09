use crate::primitives::{ID4, Point, VX};
use crate::utils::read_aligned_nullstring;
use binrw::meta::{EndianKind, ReadEndian};
use binrw::{
    binrw, BinRead, BinResult, BinWrite, Endian, NullString,
    io::{Read, Seek, Write},
};
use bitflags::bitflags;
use std::collections::BTreeMap;
use std::iter::Iterator;

// Helper function to read VX from a byte slice
fn read_vx_from_bytes(buf: &[u8]) -> Result<(VX, usize), binrw::Error> {
    if buf.len() < 2 {
        return Err(binrw::Error::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "VX truncated",
        )));
    }
    let a = u16::from_be_bytes([buf[0], buf[1]]);
    if a < 0xff00 {
        return Ok((VX::U2(a), 2));
    }
    if buf.len() < 4 {
        return Err(binrw::Error::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "VX U4 truncated",
        )));
    }
    let b = u16::from_be_bytes([buf[2], buf[3]]);
    Ok((VX::U4((((a as u32) << 16) | (b as u32)) & 0x00ff_ffff), 4))
}

bitflags! {
    /// Layer Flag
    ///
    /// The first four bits represents the item's visibility.
    ///
    /// It is possible for both `VISIBLE` and `HIDDEN` to be set, in which case the layer's
    /// visibility is in a mixed state and the true visibility is determined by the layer's
    /// children.
    ///
    /// Also note that an item may be neither a `FOREGROUND` nor a `BACKGROUND` item. In that case,
    /// it is not currently selected and thus not visible in GL. This is different from `HIDDEN`
    /// or `VISIBLE` state; an item can still be the `FOREGROUND` or `BACKGROUND` object and
    /// also `HIDDEN`.
    #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
    pub struct LayerFlag: u16 {
        /// True if layer is visible in GL
        const VISIBLE           = 0b0000_0000_0000_0001;
        /// True if layer is hidden in GL
        const HIDDEN            = 0b0000_0000_0000_0010;
        /// Set if this layer is the foreground layer
        const FOREGROUND        = 0b0000_0000_0000_0100;
        /// Set if this layer is the background layer
        const BACKGROUND        = 0b0000_0000_0000_1000;
        /// Set it this layer is displayed as a bounding box only
        const BOUNDING_BOX      = 0b0000_0000_0001_0000;
        /// Set to use linear interpolation of UVs on subdivision surfaces
        const LINEAR_UV         = 0b0000_0000_1000_0000;
        /// Allows stepping through subdivision levels when sculpting Pixar SDS models
        const MULTIRESOLUTION   = 0b0010_0000_0000_0000;
    }
}

impl Default for LayerFlag {
    fn default() -> Self { LayerFlag::VISIBLE | LayerFlag::FOREGROUND }
}

/// Determines how to move points on the boundaries of a Catmull-Clark Subdivision Surface mesh.
#[derive(BinRead, BinWrite, Debug, Default, PartialEq, Eq)]
#[br(repr=u16)]
#[bw(repr=u16)]
pub enum BoundaryRules {
    /// All positions on the boundary are moved by the smooth rule of Pixar Subdivision Surfaces.
    SmoothAll,
    /// Points with two incident edges (valence = 2) are moved by the crease rule; others are smoothed by two boundary edges.
    #[default]
    CreaseAll,
    /// Points with two incident edges (valence = 2) are moved by the smooth rule; others are smoothed by two boundary edges.
    CreaseEdges,
}

#[derive(Debug)]
pub struct PolygonGroup {
    pub polygons: PolygonList,
    pub vertex_maps: Vec<DiscontinuousVertexMap>,
    pub tags: Vec<PolygonTagMapping>,
}

impl PolygonGroup {
    pub fn new(polygons: PolygonList) -> PolygonGroup {
        let vertex_maps = vec![];
        let tags = vec![];
        PolygonGroup {
            polygons,
            vertex_maps,
            tags,
        }
    }
}

#[derive(Debug, Default)]
pub struct LayerGeometry {
    pub points: Option<Points>,
    pub bounds: Option<BoundingBox>,
    pub vertex_map_parameters: Vec<VertexMapParameter>,
    pub vertex_maps: Vec<VertexMap>,
    pub vertex_edge_maps: Vec<VertexEdgeMap>,
    pub polygons: BTreeMap<ID4, PolygonGroup>,
}

/// Value introduced in Modo version 12.0, files written before will not have this
/// field on layer chunk. In Modo you can set this value with `mesh.smoothMode`.
#[derive(BinRead, BinWrite, Debug, Default, PartialEq, Eq)]
#[br(repr=u16)]
#[bw(repr=u16)]
pub enum Smoothing {
    /// Smooths the entire layer at all times.
    #[default]
    AlwaysEnabled,
    /// Disables smoothing only when a deformer is attached to the item layer.
    DisabledWithDeformers,
    /// Eliminates smoothing for the item at all times.
    AlwaysDisabled,
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MultiresolutionState: u32 {
        const ENABLED = 1;
        const SELECTED = 2;
    }
}

/// Displacement data for multiresolution layers
#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct DisplacementVector {
    /// Point index into the subdivided geometry
    pub point_index: u32,
    /// Displacement offset
    pub offset: [f32; 3],
}

/// Multiresolution Sculpt Layer
///
/// According to lxmesh.h in the lxsdk this was added in Modo 901
/// "Multi-Resolution layers are new displacement data for 901. Displacement
/// vectors in layers are composited based on the opacity ratio."
#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct MultiresolutionLayer {
    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,

    pub num_points: u32,

    pub displacement_count: u32,

    /// The active layer will be marked as SELECTED, users can also disable layers
    /// by clicking the eye icon in the sculpt layers UI in Modo.
    #[br(map=|mask: u32| MultiresolutionState::from_bits_retain(mask))]
    #[bw(map=|mask: &MultiresolutionState| mask.bits())]
    pub state: MultiresolutionState,

    // Unknown bytes between the state and opacity
    pub unk0: u32,

    pub opacity: f32,

    // Unknown bytes after opacity and before the displacements
    pub unk1: [u32; 3],

    #[br(count=displacement_count)]
    pub displacements: Vec<DisplacementVector>,
}

/// Layer (`LAYR`)
///
/// Represents an editable geometry layer in Modo. Unlike static meshes (trisurfs),
/// layers support full component-level editing, subdivision surfaces, morph maps,
/// and deformers.
///
/// Signals the start of a new layer. All the data chunks which follow will be
/// included in this layer until another layer chunk is encountered
#[binrw]
#[derive(Debug)]
#[br(big, import(build: Option<u32>))]
#[bw(big, import(build: Option<u32>))]
pub struct Layer {
    pub index: u16,

    #[br(map = |x: u16| LayerFlag::from_bits_retain(x))]
    #[bw(map = |x: &LayerFlag| x.bits())]
    pub flags: LayerFlag,

    pub pivot: [f32; 3],

    #[br(align_after = 2)]
    #[bw(align_after = 2)]
    pub name: NullString,

    /// Legacy parent index for LWO2 compatibility, always -1 (0xffff).
    ///
    /// Parentage is defined by a LINK subchunk with graph "parent"
    /// (`LXsGRAPH_PARENT`, lxidef.h) on the ITEM chunk instead.
    pub parent: u16,

    /// Specifies to what degree an SDS model is divided.
    pub subdivision_level: f32,

    /// Curve angle in radians
    pub curve_angle: f32,

    /// 3x3 Matrix for scale and rotation (I think, only seen as identity in all samples )
    pub matrix: [f32; 9],

    pub reference: u32,

    /// Controls the number of polygons used when parametrically defining a surface with curves.
    pub spline_patch_level: u16,

    pub future_expansion: [u16; 3],

    pub boundary_rules: BoundaryRules,

    /// Sets an independent render level for subdividing the geometry only when render commands are invoked.
    pub catmull_render_level: u16,

    #[br(if(flags.contains(LayerFlag::MULTIRESOLUTION)))]
    #[bw(
        if(flags & LayerFlag::MULTIRESOLUTION.bits() != 0),
        try_calc=u32::try_from(displacements.len())
    )]
    pub displacement_count: u32,

    #[br(if(flags.contains(LayerFlag::MULTIRESOLUTION)), count=displacement_count)]
    #[bw(if(flags & LayerFlag::MULTIRESOLUTION.bits() != 0))]
    pub displacements: Vec<DisplacementVector>,

    /// Controls how finely a Catmull-Clark surface is subdivided.
    pub catmull_subdivision_level: u16,

    /// Used to step through subdivision levels (up to the maximum defined by the subdivision level) when multiresolution is enabled.
    pub catmull_current_level: u16,

    /// Sets an independent render level for subdividing the geometry only when render commands are invoked.
    pub subdivision_render_level: u16,

    /// Stores normal vectors in memory to increase brush stroke performance when
    /// sculpting a multi-resolution mesh. Introduced Modo 901, which if my Google
    /// search doesn't fail me should be build number 85499, and potentially first
    /// time APPV was introduced.
    #[br(map = |x: u16| x != 0, if(build.unwrap_or(85499u32) >= 85499u32, true))]
    #[bw(map = |x: &bool| u16::from(*x), if(build.unwrap_or(85499u32) >= 85499u32))]
    pub cache_normal_vectors: bool,

    #[br(if(build.unwrap_or(484290u32) >= 484290u32, Smoothing::default()))]
    #[bw(if(build.unwrap_or(484290u32) >= 484290u32))]
    pub smoothing: Smoothing,

    /// Number of multiresolution layers
    #[br(if(flags.contains(LayerFlag::MULTIRESOLUTION)))]
    #[bw(if(flags & LayerFlag::MULTIRESOLUTION.bits() != 0))]
    pub num_layers: u32,

    #[br(if(flags.contains(LayerFlag::MULTIRESOLUTION)), count=num_layers)]
    #[bw(if(flags & LayerFlag::MULTIRESOLUTION.bits() != 0))]
    pub multires: Vec<MultiresolutionLayer>,

    // Unknown tailing two bytes only found when layer is multiresolution
    #[br(if(flags.contains(LayerFlag::MULTIRESOLUTION)))]
    #[bw(if(flags & LayerFlag::MULTIRESOLUTION.bits() != 0))]
    pub mulres_tail: u16,

    #[br(ignore)]
    #[bw(ignore)]
    pub geometry: LayerGeometry,
}

/// Points (`PNTS`)
///
/// List of x,y,z float triplets. Number of points is chunk size / 12. Must come before `VMAP`, `VMED`,
/// `POLS` and `VMAD` which will index into this point list with a zero based variable index (`VX`)
///
/// Coordinate system is left handed, and coordinates are relative to the pivot point of last seen (`LAYR`) chunk.  
#[derive(BinRead, BinWrite, Debug)]
#[br(big, import(count: u32))]
#[bw(big)]
pub struct Points(#[br( count = count )] pub Vec<Point>);

impl Points {
    pub fn as_slice(&self) -> &[Point] {
        &self.0
    }
    pub fn iter(&self) -> impl Iterator<Item = &Point> {
        self.0.iter()
    }
    pub fn len(&self) -> usize {
        self.0.len()
    }
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Bounding Box (`BBOX`)
///
/// Optional chunk storing upper and lower corner of the bounding box.
#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
#[bw(big)]
pub struct BoundingBox {
    pub min: Point,
    pub max: Point,
}

#[derive(BinRead, BinWrite, Debug, PartialEq)]
#[br(repr=i32)]
#[bw(repr=i32)]
pub enum UvSubdivisionKind {
    Linear,
    Subpatch,
    SubpatchLinearCorners,
    SubpatchLinearEdges,
    SubpatchDiscoEdges,
}

/// Vertex Map Parameters (`VMPA`)
///
/// Describes special properties of VMAP
#[derive(BinRead, BinWrite, Debug)]
#[br(big)]
pub struct VertexMapParameter {
    pub uv_subdivision: UvSubdivisionKind,
    pub sketch_color: i32,
}

/// Vertex Map (`VMAP`)
///
/// Associates a set of floating-point vectors with a set of points from the most recent `PNTS` chunk.
///
/// Common types:
/// - `PICK` (0): Selection set. Marks points for quick selection.
/// - `WGHT` (1): Weight maps. Used to alter the influence of deformers.
/// - `TXUV` (2): UV Texture maps.
/// - `RGB` (3) / `RGBA` (4): Color maps.
/// - `MORF` (3): Vertex displacement deltas.
/// - `SPOT` (3): Absolute vertex displacements.
/// - `NORM` (3): Surface normals.
/// - `TBAS` (6): Tangent basis and bitangent.
/// - `BSPL` (1): B-Spline weights.
/// - `OPOS` (3): Object positions.
#[derive(BinWrite, Debug)]
pub struct VertexMap {
    pub kind: ID4,
    pub dimension: u16,
    #[bw(align_after = 2)]
    pub name: NullString,
    pub data: Vec<(VX, Vec<f32>)>,
}

impl BinRead for VertexMap {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let kind = ID4::read_be(reader)?;
        let dimension = u16::read_be(reader)?;
        let name = read_aligned_nullstring(reader)?;

        let mut data = vec![];

        // remaining bytes in chunk
        let data_size: usize = size as usize - (6 + ((name.len() + 2) & !1));

        let mut buf = vec![0u8; data_size];
        reader.read_exact(&mut buf)?;

        let mut offset: usize = 0;
        while offset < data_size {
            let (index, consumed) = read_vx_from_bytes(&buf[offset..])?;
            offset += consumed;
            let values: Vec<f32> = buf
                .get(offset..offset + (4 * dimension as usize))
                .ok_or_else(|| {
                    binrw::Error::Io(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "unexpected eof",
                    ))
                })?
                .chunks_exact(4)
                .map(|b| f32::from_be_bytes(b.try_into().unwrap()))
                .collect();
            offset += 4 * dimension as usize;

            data.push((index, values));
        }

        Ok(VertexMap {
            kind,
            dimension,
            name,
            data,
        })
    }
}

/// Vertex Edge Map (`VMED`)
///
/// Associates floating-point values with edges defined by two vertex indices from the most recent `PNTS` chunk.
///
/// Common types:
/// - `SUBV` (1): Subdivision edge weights
/// - `EPCK` (0): Edge selection sets
#[derive(BinWrite, Debug)]
pub struct VertexEdgeMap {
    pub kind: ID4,
    pub dimension: u16,
    #[bw(align_after = 2)]
    pub name: NullString,
    pub data: Vec<(VX, VX, Vec<f32>)>,
}

impl BinRead for VertexEdgeMap {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let kind = ID4::read_be(reader)?;
        let dimension = u16::read_be(reader)?;
        let name = read_aligned_nullstring(reader)?;

        let mut data = vec![];

        // remaining bytes in chunk
        let data_size: usize = size as usize - (6 + ((name.len() + 2) & !1));

        let mut buf = vec![0u8; data_size];
        reader.read_exact(&mut buf)?;

        let mut offset: usize = 0;
        while offset < data_size {
            let (vertex_a, consumed) = read_vx_from_bytes(&buf[offset..])?;
            offset += consumed;

            let (vertex_b, consumed) = read_vx_from_bytes(&buf[offset..])?;
            offset += consumed;

            let values_len = 4 * dimension as usize;
            let values: Vec<f32> = buf
                .get(offset..offset + values_len)
                .ok_or_else(|| {
                    binrw::Error::Io(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "unexpected eof",
                    ))
                })?
                .chunks_exact(4)
                .map(|b| f32::from_be_bytes(b.try_into().unwrap()))
                .collect();
            offset += values_len;

            data.push((vertex_a, vertex_b, values));
        }

        Ok(VertexEdgeMap {
            kind,
            dimension,
            name,
            data,
        })
    }
}

/// Discontinuous Vertex Map (`VMAD`)
///
/// Used for data that can be discontinuous at a single point (e.g., UV seams).
/// Associates vectors with specific polygon vertices (indexed by vertex and polygon)
/// rather than global points. Supports the mostly same types as `VMAP`, exceptions
/// are MORF and SPOT.
#[derive(BinWrite, Debug)]
pub struct DiscontinuousVertexMap {
    pub kind: ID4,
    pub dimension: u16,
    #[bw(align_after = 2)]
    pub name: NullString,
    pub data: Vec<(VX, VX, Vec<f32>)>,
}

impl BinRead for DiscontinuousVertexMap {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let kind = ID4::read_be(reader)?;
        let dimension = u16::read_be(reader)?;
        let name = read_aligned_nullstring(reader)?;

        let mut data = vec![];

        // remaining bytes in chunk
        let data_size: usize = size as usize - (6 + ((name.len() + 2) & !1));

        let mut buf = vec![0u8; data_size];
        reader.read_exact(&mut buf)?;

        let mut offset: usize = 0;
        while offset < data_size {
            let (vertex_index, consumed) = read_vx_from_bytes(&buf[offset..])?;
            offset += consumed;

            let (polygon_index, consumed) = read_vx_from_bytes(&buf[offset..])?;
            offset += consumed;

            let values_len = 4 * dimension as usize;
            let values: Vec<f32> = buf
                .get(offset..offset + values_len)
                .ok_or_else(|| {
                    binrw::Error::Io(std::io::Error::new(
                        std::io::ErrorKind::UnexpectedEof,
                        "unexpected eof",
                    ))
                })?
                .chunks_exact(4)
                .map(|b| f32::from_be_bytes(b.try_into().unwrap()))
                .collect();
            offset += values_len;

            data.push((vertex_index, polygon_index, values));
        }

        Ok(DiscontinuousVertexMap {
            kind,
            dimension,
            name,
            data,
        })
    }
}

#[derive(BinWrite, Debug)]
pub struct Polygon {
    pub vertex_count: u16,
    pub flags: Option<u32>,
    pub vertex_index: Vec<VX>,
}

bitflags! {
    #[derive(Debug, PartialEq, Eq)]
    pub struct CurveHandle: u8 {
        const Start     = 0x1;
        const End       = 0x2;
        const Closed    = 0x3;
    }
}

fn read_polygon_from_bytes(buf: &[u8], kind: ID4) -> Result<(Polygon, usize), binrw::Error> {
    if buf.len() < 2 {
        return Err(binrw::Error::Io(std::io::Error::new(
            std::io::ErrorKind::UnexpectedEof,
            "polygon vertex_count truncated",
        )));
    }
    let vertex_count = u16::from_be_bytes([buf[0], buf[1]]);
    let mut offset = 2usize;

    let is_curve = kind == "HCRV" || kind == "BCRV" || kind == "BSPL";
    let flags = if is_curve {
        if buf.len() < offset + 4 {
            return Err(binrw::Error::Io(std::io::Error::new(
                std::io::ErrorKind::UnexpectedEof,
                "polygon flags truncated",
            )));
        }
        let f = u32::from_be_bytes([
            buf[offset],
            buf[offset + 1],
            buf[offset + 2],
            buf[offset + 3],
        ]);
        offset += 4;
        Some(f)
    } else {
        None
    };

    let mut vertex_index = Vec::with_capacity(vertex_count as usize);
    for _ in 0..vertex_count {
        let (vx, consumed) = read_vx_from_bytes(&buf[offset..])?;
        vertex_index.push(vx);
        offset += consumed;
    }

    Ok((
        Polygon {
            vertex_count,
            flags,
            vertex_index,
        },
        offset,
    ))
}

/// Each polygon is defined by a vertex count followed by a list of indices into the most recent PNTS chunk.
///
/// For writing POLS, the vertex list for each polygon should begin at a convex vertex and proceed clockwise
/// as seen from the visible side. Polygons are single-sided (double-sidedness is a possible surface property),
/// and the normal is defined as the cross product of the first and last edges.
///
/// Starting from version 701, HCRV & BCRV chunks, and from version 801, the LINE chunk,
/// utilize a separate 'flags' U4, which allows the vertex count to be represented by a full U2.
#[derive(BinWrite, Debug)]
pub struct PolygonList {
    pub kind: ID4,
    pub polygons: Vec<Polygon>,
}

impl ReadEndian for PolygonList {
    const ENDIAN: EndianKind = EndianKind::Endian(Endian::Big);
}

impl BinRead for PolygonList {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        size: Self::Args<'_>,
    ) -> BinResult<PolygonList> {
        let mut buf = vec![0u8; size as usize];
        reader.read_exact(&mut buf)?;

        let kind = ID4::from_bytes([buf[0], buf[1], buf[2], buf[3]]).map_err(|e| {
            binrw::Error::Custom {
                pos: 0,
                err: Box::new(e),
            }
        })?;

        let mut polygons = Vec::new();
        let mut offset = 4usize;
        while offset < buf.len() {
            let (poly, consumed) = read_polygon_from_bytes(&buf[offset..], kind)?;
            polygons.push(poly);
            offset += consumed;
        }
        Ok(PolygonList { kind, polygons })
    }
}

/// Polygon Tag Mapping (`PTAG`)
///
/// Associates tags of a given type with polygons in the most recent `POLS` chunk.
/// The polygon is identified by an index into the `POLS` chunk, and the tag is
/// an index into the [`crate::meta::ItemTags`] chunk.
///
/// Common tag types:
/// - `MATR`: Material assignment.
/// - `PART`: The part the polygon belongs to.
/// - `PICK`: A selection set the polygon belongs to.
/// - `SMGP`: The smoothing group the polygon belongs to.
/// - `FONT`, `JUST`, `TEXT`: Used when `POLS` specifies polygons of type 'TEXT'.
/// - `SURF`: The surface assigned to the polygon.
#[derive(Debug)]
pub struct PolygonTagMapping {
    /// Tag kind, like MATR or PART
    pub kind: ID4,
    /// Storing index into previous POLS and index into TAGS (see meta.rs ItemTags)
    pub tags: BTreeMap<VX, u16>,
}

impl BinRead for PolygonTagMapping {
    type Args<'a> = u32;

    fn read_options<R: Read + Seek>(
        reader: &mut R,
        _endian: Endian,
        size: Self::Args<'_>,
    ) -> BinResult<Self> {
        let start = reader.stream_position()?;
        let kind = ID4::read_be(reader)?;
        let mut tags = BTreeMap::new();
        while reader.stream_position()? - start < size as u64 {
            let poly = VX::read_be(reader)?;
            let tag = u16::read_be(reader)?;
            tags.insert(poly, tag);
        }
        Ok(PolygonTagMapping { kind, tags })
    }
}

impl BinWrite for PolygonTagMapping {
    type Args<'a> = ();

    fn write_options<W: Write + Seek>(
        &self,
        writer: &mut W,
        _endian: Endian,
        (): Self::Args<'_>,
    ) -> BinResult<()> {
        self.kind.write_options(writer, _endian, ())?;
        for (poly, tag) in &self.tags {
            poly.write_options(writer, _endian, ())?;
            tag.write_options(writer, _endian, ())?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChunkHeader;
    use binrw::{BinReaderExt, BinWriterExt};
    use std::io::Cursor;

    #[test]
    fn variable_index_from_bytes() {
        let bytes = [0xfe, 0xff, 0xff, 0x00, 0xff, 0x00];

        let (small_index, offset) = read_vx_from_bytes(&bytes[..]).unwrap();
        let (big_index, _) = read_vx_from_bytes(&bytes[offset..]).unwrap();

        assert_eq!(small_index, VX::U2(65_279));
        assert_eq!(big_index, VX::U4(65_280));
    }

    #[test]
    fn default_empty_layer() {
        // This is testing a default layer, opening a new scene with safe mode should
        // produce this layer artefact.
        //
        // Potentially redundant test, as we are testing this in integration.rs when
        // roundtripping default.lxo
        //
        // To recreate this fixture, run modo_cl or modo in safe mode. 
        //
        // ```lxm
        // scene.saveAs {path/to/scene.lxo} $LXOB false
        // ```
        //
        // Then xxd -i to pull the layer bytes. You can use the dump.rs to find byte
        // offset and chunk size.
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x4c, 0x41, 0x59, 0x52, 0x00, 0x00, 0x00, 0x5a, 0x00, 0x00, 0x00, 0x05,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0xff, 0xff, 0x40, 0x00, 0x00, 0x00, 0x3d, 0xb2, 0xb8, 0xc2,
            0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01, 0x00, 0x02, 0x00, 0x02, 0x00, 0x02, 0x00, 0x01, 0x00, 0x01,
            0x00, 0x00
        ]);

        let header: ChunkHeader = reader.read_be().unwrap();
        let layer: Layer = reader.read_be().unwrap();

        assert_eq!(layer.index, 0);
        assert_eq!(layer.flags, LayerFlag::default());
        assert_eq!(layer.pivot, [0.0f32;3]);
        assert!(layer.name.is_empty());
        assert_eq!(layer.parent, 0xffff);
        assert_eq!(layer.subdivision_level, 2.0f32);
        assert_eq!(layer.curve_angle.to_degrees(), 5.0);
        assert_eq!(layer.matrix, [
            1.0, 0.0, 0.0,
            0.0, 1.0, 0.0,
            0.0, 0.0, 1.0
        ]);
        assert_eq!(layer.reference, 0);
        assert_eq!(layer.spline_patch_level, 16);

        // Only ever witnessed this being zero, so might make field private
        // and not have any accessors
        assert_eq!(layer.future_expansion, [0u16; 3]);

        assert_eq!(layer.boundary_rules, BoundaryRules::CreaseAll);

        assert_eq!(layer.catmull_render_level, 2);
        assert_eq!(layer.catmull_subdivision_level, 2);
        assert_eq!(layer.catmull_current_level, 2);

        assert_eq!(layer.subdivision_render_level, 1);
        assert!(layer.cache_normal_vectors);
        assert_eq!(layer.smoothing, Smoothing::AlwaysEnabled);

        assert!(layer.multires.is_empty());

        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn test_parse_cube_points() {
        let mut reader = Cursor::new([
            b'P', b'N', b'T', b'S', 0x00, 0x00, 0x00, 0x60, 0xbf, 0x00, 0x00, 0x00, 0xbf, 0x00,
            0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00,
            0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0xbf, 0x00,
            0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00,
            0xbf, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00,
            0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00,
            0x3f, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0x3f, 0x00,
            0x00, 0x00, 0xbf, 0x00, 0x00, 0x00,
        ]);

        let header: ChunkHeader = reader.read_be().unwrap();
        let points = Points::read_args(&mut reader, (header.size / 12,)).unwrap();

        assert_eq!(points.0.len(), 8);
    }

    #[test]
    fn test_parse_cube_polygons() {
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x40, 0x46, 0x41, 0x43, 0x45, 0x00, 0x04,
            0x00, 0x00, 0x00, 0x03, 0x00, 0x02, 0x00, 0x01, 0x00, 0x04, 0x00, 0x04, 0x00, 0x00,
            0x00, 0x01, 0x00, 0x05, 0x00, 0x04, 0x00, 0x05, 0x00, 0x01, 0x00, 0x02, 0x00, 0x06,
            0x00, 0x04, 0x00, 0x06, 0x00, 0x02, 0x00, 0x03, 0x00, 0x07, 0x00, 0x04, 0x00, 0x07,
            0x00, 0x03, 0x00, 0x00, 0x00, 0x04, 0x00, 0x04, 0x00, 0x04, 0x00, 0x05, 0x00, 0x06,
            0x00, 0x07,
        ]);

        let header: ChunkHeader = reader.read_be().unwrap();
        let polygon_list = PolygonList::read_args(&mut reader, header.size).unwrap();

        assert_eq!(polygon_list.kind, "FACE");
        assert!(
            polygon_list
                .polygons
                .iter()
                .all(|polygon| polygon.vertex_count == 4)
        );
    }

    #[test]
    fn cube_bounding_box() {
        let mut reader = Cursor::new([
            0x42, 0x42, 0x4f, 0x58, 0x00, 0x00, 0x00, 0x18, 0xbf, 0x00, 0x00, 0x00, 0xbf, 0x00,
            0x00, 0x00, 0xbf, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x00, 0x00, 0x00,
            0x3f, 0x00, 0x00, 0x00,
        ]);

        let _ = ChunkHeader::read_be(&mut reader).unwrap();
        let bounds = BoundingBox::read_be(&mut reader).unwrap();

        assert_eq!(bounds.min, [-0.5, -0.5, -0.5].into());
        assert_eq!(bounds.max, [0.5, 0.5, 0.5].into());
    }

    #[test]
    fn cube_vertex_map_parameters() {
        let mut reader = Cursor::new([0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x06]);
        let vmpa = VertexMapParameter::read_be(&mut reader).unwrap();

        assert_eq!(vmpa.uv_subdivision, UvSubdivisionKind::Subpatch);
        assert_eq!(vmpa.sketch_color, 6);
    }

    #[test]
    fn cube_vertex_map() {
        let mut reader = Cursor::new([
            0x56, 0x4d, 0x41, 0x50, 0x00, 0x00, 0x00, 0x5e, 0x54, 0x58, 0x55, 0x56, 0x00, 0x02,
            0x54, 0x65, 0x78, 0x74, 0x75, 0x72, 0x65, 0x00, 0x00, 0x07, 0x3e, 0x80, 0x00, 0x00,
            0x3f, 0x2a, 0xaa, 0xab, 0x00, 0x06, 0x3f, 0x00, 0x00, 0x00, 0x3f, 0x2a, 0xaa, 0xab,
            0x00, 0x05, 0x3f, 0x40, 0x00, 0x00, 0x3f, 0x2a, 0xaa, 0xab, 0x00, 0x04, 0x3f, 0x80,
            0x00, 0x00, 0x3f, 0x2a, 0xaa, 0xab, 0x00, 0x03, 0x3e, 0x80, 0x00, 0x00, 0x3e, 0xaa,
            0xaa, 0xab, 0x00, 0x02, 0x3f, 0x00, 0x00, 0x00, 0x3e, 0xaa, 0xaa, 0xab, 0x00, 0x01,
            0x3f, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3e, 0x80, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00,
        ]);
        let header: ChunkHeader = reader.read_be().unwrap();
        let vmap = VertexMap::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(vmap.kind, "TXUV");
        assert_eq!(vmap.dimension, 2);
        assert_eq!(vmap.name, "Texture".into());
        assert_eq!(
            vmap.data,
            vec![
                (VX::U2(7), vec![0.25, 0.6666667]),
                (VX::U2(6), vec![0.5, 0.6666667]),
                (VX::U2(5), vec![0.75, 0.6666667]),
                (VX::U2(4), vec![1.0, 0.6666667]),
                (VX::U2(3), vec![0.25, 0.33333334]),
                (VX::U2(2), vec![0.5, 0.33333334]),
                (VX::U2(1), vec![0.5, 0.0]),
                (VX::U2(0), vec![0.25, 0.0]),
            ]
        );
    }

    #[test]
    fn cube_discontinous_vertex_map() {
        let mut reader = Cursor::new([
            0x56, 0x4d, 0x41, 0x44, 0x00, 0x00, 0x00, 0x62, 0x54, 0x58, 0x55, 0x56, 0x00, 0x02,
            0x54, 0x65, 0x78, 0x74, 0x75, 0x72, 0x65, 0x00, 0x00, 0x01, 0x00, 0x01, 0x3f, 0x40,
            0x00, 0x00, 0x3e, 0xaa, 0xaa, 0xab, 0x00, 0x00, 0x00, 0x01, 0x3f, 0x80, 0x00, 0x00,
            0x3e, 0xaa, 0xaa, 0xab, 0x00, 0x01, 0x00, 0x02, 0x3f, 0x40, 0x00, 0x00, 0x3e, 0xaa,
            0xaa, 0xab, 0x00, 0x04, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x2a, 0xaa, 0xab,
            0x00, 0x00, 0x00, 0x04, 0x00, 0x00, 0x00, 0x00, 0x3e, 0xaa, 0xaa, 0xab, 0x00, 0x04,
            0x00, 0x05, 0x3e, 0x80, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x05, 0x00, 0x05,
            0x3f, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
        ]);

        let header: ChunkHeader = reader.read_be().unwrap();
        let _vmap = DiscontinuousVertexMap::read_be_args(&mut reader, header.size).unwrap();
        assert_eq!(
            reader.stream_position().unwrap(),
            106,
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn cube_matr_ptags() {
        let mut reader = Cursor::new([
            0x50, 0x54, 0x41, 0x47, 0x00, 0x00, 0x00, 0x1c, 0x4d, 0x41, 0x54, 0x52, 0x00, 0x00,
            0x00, 0x01, 0x00, 0x01, 0x00, 0x01, 0x00, 0x02, 0x00, 0x01, 0x00, 0x03, 0x00, 0x01,
            0x00, 0x04, 0x00, 0x01, 0x00, 0x05, 0x00, 0x01,
        ]);
        let header: ChunkHeader = reader.read_be().unwrap();
        let ptags = PolygonTagMapping::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(ptags.tags.len(), 6);
        assert!(ptags.tags.iter().all(|(_, v)| *v == 1));
    }

    #[test]
    fn bezier_curve_polygons() {
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x66, 0x42, 0x43, 0x52, 0x56, 0x00, 0x2e,
            0x00, 0x00, 0x1a, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02, 0x00, 0x03, 0x00, 0x04,
            0x00, 0x05, 0x00, 0x06, 0x00, 0x07, 0x00, 0x08, 0x00, 0x09, 0x00, 0x0a, 0x00, 0x0b,
            0x00, 0x0c, 0x00, 0x0d, 0x00, 0x0e, 0x00, 0x0f, 0x00, 0x10, 0x00, 0x11, 0x00, 0x12,
            0x00, 0x13, 0x00, 0x14, 0x00, 0x15, 0x00, 0x16, 0x00, 0x17, 0x00, 0x18, 0x00, 0x19,
            0x00, 0x1a, 0x00, 0x1b, 0x00, 0x1c, 0x00, 0x1d, 0x00, 0x1e, 0x00, 0x1f, 0x00, 0x20,
            0x00, 0x21, 0x00, 0x22, 0x00, 0x23, 0x00, 0x24, 0x00, 0x25, 0x00, 0x26, 0x00, 0x27,
            0x00, 0x28, 0x00, 0x29, 0x00, 0x2a, 0x00, 0x2b, 0x00, 0x2c, 0x00, 0x2d,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let pols = PolygonList::read_args(&mut reader, header.size).unwrap();

        assert_eq!(pols.kind, "BCRV");
        assert_eq!(pols.polygons.len(), 1);
        assert_eq!(pols.polygons[0].vertex_count, 46);
        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn named_multiresolution_layer() {
        let mut reader = Cursor::new([
            0x4c, 0x41, 0x59, 0x52, 0x00, 0x00, 0x00, 0x9a, 0x00, 0x02, 0x20, 0x05, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4d, 0x75, 0x6c, 0x74,
            0x69, 0x72, 0x65, 0x73, 0x6f, 0x6c, 0x75, 0x74, 0x69, 0x6f, 0x6e, 0x00, 0xff, 0xff,
            0x40, 0x00, 0x00, 0x00, 0x3e, 0x86, 0x0a, 0x92, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x02,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x4c, 0x61, 0x79, 0x65, 0x72, 0x20,
            0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03,
            0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let layer = Layer::read_be(&mut reader).unwrap();

        assert_eq!(layer.index, 2);
        assert_eq!(layer.flags, LayerFlag::default() | LayerFlag::MULTIRESOLUTION);
        assert_eq!(layer.pivot, [0f32; 3]);
        assert_eq!(layer.name, "Multiresolution".into());
        assert_eq!(layer.parent, 0xffff);
        assert_eq!(layer.subdivision_level, 2f32);
        assert_eq!(layer.spline_patch_level, 3);
        assert_eq!(layer.curve_angle, 15f32.to_radians());

        assert_eq!(layer.multires.len(), 1);

        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn nameless_multiresolution_layer() {
        let mut reader = Cursor::new([
            0x4c, 0x41, 0x59, 0x52, 0x00, 0x00, 0x00, 0x8c, 0x00, 0x01, 0x20, 0x05, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
            0x40, 0x00, 0x00, 0x00, 0x3d, 0xb2, 0xb8, 0xc2, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00, 0x00, 0x02, 0x00, 0x02, 0x00, 0x02,
            0x00, 0x01, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x4c, 0x61, 0x79, 0x65, 0x72, 0x20,
            0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03,
            0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let layer = Layer::read_be(&mut reader).unwrap();

        assert_eq!(layer.index, 1);
        assert_eq!(layer.flags, LayerFlag::default() | LayerFlag::MULTIRESOLUTION);
        assert_eq!(layer.pivot, [0f32; 3]);
        assert!(layer.name.is_empty());
        assert_eq!(layer.parent, 0xffff);
        assert_eq!(layer.subdivision_level, 2f32);

        assert_eq!(layer.multires.len(), 1);

        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn three_layers_multiresolution() {
        // A multiresolution mesh can contain multiple layers, see the included
        // macro for how to reproduce the layer artefact for this test.
        //
        // This will be a unit cube, converted to catmull-clark subdivision and
        // multiresolution. Layer 0 is the default layer name, unless different
        // setting in Modo preferences. The two added layers are added to match
        // results from adding through the UI.
        //
        // We also change some settings on the layers, like setting layer 1
        // state to not be enabled. As layer 2 was created last that will be
        // selected as well as enabled. And layer 0 has it's opacity changed to
        // 15% which translates to 0.15 here.
        //
        // There will be no sculpting data on any of the layers.
        //
        // ```lxm
        // !!item.delete
        // script.implicit {Unit Cube Item}
        // mesh.multireso mulreso:true convert:true
        // mesh.multiresLayerOpacity item:Cube layer:0 opacity:0.15
        // mesh.multiresLayerNew item:Cube name:{Layer 1}
        // mesh.multiresLayerEnable item:Cube layer:1 enable:false
        // mesh.multiresLayerNew item:Cube name:{Layer 2}
        // mesh.presetSave "path/to/mesh.lxl"
        // ```
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x4c, 0x41, 0x59, 0x52, 0x00, 0x00, 0x00, 0xe0, 0x00, 0x00, 0x20, 0x05,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x43, 0x75, 0x62, 0x65, 0x00, 0x00, 0xff, 0xff, 0x40, 0x00, 0x00, 0x00,
            0x3d, 0xb2, 0xb8, 0xc2, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x02, 0x00, 0x02, 0x00, 0x02, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
            0x00, 0x03, 0x4c, 0x61, 0x79, 0x65, 0x72, 0x20, 0x30, 0x00, 0x00, 0x00,
            0x00, 0x62, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00,
            0x00, 0x00, 0x3e, 0x19, 0x99, 0x9a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4c, 0x61, 0x79, 0x65, 0x72, 0x20,
            0x31, 0x00, 0x00, 0x00, 0x00, 0x62, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x4c, 0x61,
            0x79, 0x65, 0x72, 0x20, 0x32, 0x00, 0x00, 0x00, 0x00, 0x62, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let layer = Layer::read_be(&mut reader).unwrap();

        // I will ignore all fields for LAYR except those for the multiresolution
        // layers in this test.

        assert!(layer.displacements.is_empty());
        
        assert_eq!(layer.num_layers, 3);

        assert_eq!(layer.multires[0].name, "Layer 0".into());
        assert_eq!(layer.multires[0].num_points, 98u32);
        assert_eq!(layer.multires[0].displacement_count, 0u32);
        assert_eq!(layer.multires[0].opacity, 0.15f32);
        assert_eq!(layer.multires[0].state, MultiresolutionState::ENABLED);

        assert_eq!(layer.multires[1].name, "Layer 1".into());
        assert_eq!(layer.multires[1].num_points, 98u32);
        assert_eq!(layer.multires[1].displacement_count, 0u32);
        assert!(layer.multires[1].state.is_empty());
        
        assert_eq!(layer.multires[2].name, "Layer 2".into());
        assert_eq!(layer.multires[2].num_points, 98u32);
        assert_eq!(layer.multires[2].displacement_count, 0u32);
        assert_eq!(
            layer.multires[2].state,
            MultiresolutionState::ENABLED|MultiresolutionState::SELECTED
        );

        // Final check we did consume all bytes for the layer chunk
        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn default_multiresolution_layer() {
        // This is an isolated multiresolution layer with default settings
        //
        // ```lxm
        // !!item.delete
        // script.implicit {Unit Cube Item}
        // mesh.multireso mulreso:true convert:true
        // mesh.presetSave "path/to/mesh.lxl"
        // ```
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x4c, 0x61, 0x79, 0x65, 0x72, 0x20, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00,
            0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00
        ]);

        let layer = MultiresolutionLayer::read_be(&mut reader).unwrap();

        assert_eq!(layer.name, "Layer 0".into());
        assert_eq!(layer.num_points, 0);
        assert_eq!(layer.displacement_count, 0);
        assert_eq!(
            layer.state, 
            MultiresolutionState::ENABLED | MultiresolutionState::SELECTED
        );
        assert_eq!(layer.opacity, 1.0);
        assert!(layer.displacements.is_empty());
    }

    #[test]
    fn pols_face_triangle() {
        // Created by making a flat cylinder, with 3 sides.
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x0c, 0x46, 0x41, 0x43, 0x45, 0x00, 0x03,
            0x00, 0x00, 0x00, 0x02, 0x00, 0x01,
        ]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let pols = PolygonList::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(pols.kind, "FACE");
        assert_eq!(pols.polygons.len(), 1);
        assert_eq!(pols.polygons[0].vertex_count, 3);
        assert_eq!(
            pols.polygons[0].vertex_index,
            vec![VX::U2(0), VX::U2(2), VX::U2(1)]
        );

        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn pols_face_quad() {
        // Created by making a flat cube,
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x0e, 0x46, 0x41, 0x43, 0x45, 0x00, 0x04,
            0x00, 0x00, 0x00, 0x03, 0x00, 0x02, 0x00, 0x01,
        ]);
        let header = ChunkHeader::read_be(&mut reader).unwrap();
        let pols = PolygonList::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(pols.kind, "FACE");
        assert_eq!(pols.polygons.len(), 1);
        assert_eq!(pols.polygons[0].vertex_count, 4);
        assert_eq!(
            pols.polygons[0].vertex_index,
            vec![VX::U2(0), VX::U2(3), VX::U2(2), VX::U2(1)]
        );

        assert_eq!(
            reader.stream_position().unwrap(),
            (header.size + 8).into(),
            "Failed to read the whole chunk"
        );
    }

    #[test]
    fn pols_curve_start() {
        // This is a POLS chunks, which represents a curve in Modo with four points.
        // Where we've set Start = True
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x12, 0x48, 0x43, 0x52, 0x56,
            0x00, 0x04, 0x00, 0x00, 0x1a, 0x01, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02,
            0x00, 0x03,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "POLS");
        assert_eq!(header.size, 18u32);

        let pols = PolygonList::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(pols.kind, "HCRV");
        assert_eq!(pols.polygons.len(), 1);
        assert_eq!(
            pols.polygons[0].flags.unwrap() as u8,
            CurveHandle::Start.bits()
        );

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&pols).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn pols_curve_end() {
        // This is a POLS chunks, which represents a curve in Modo with four points.
        // Where we've set End = True
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x12, 0x48, 0x43, 0x52, 0x56,
            0x00, 0x04, 0x00, 0x00, 0x1a, 0x02, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02,
            0x00, 0x03,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "POLS");
        assert_eq!(header.size, 18u32);

        let pols = PolygonList::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(pols.kind, "HCRV");
        assert_eq!(pols.polygons.len(), 1);
        assert_eq!(
            pols.polygons[0].flags.unwrap() as u8,
            CurveHandle::End.bits()
        );

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&pols).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn pols_curve_closed() {
        // This is a POLS chunks, which represents a curve in Modo with four points.
        // Where we've set Closed = True
        #[rustfmt::skip]
        let mut reader = Cursor::new([
            0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x18, 0x48, 0x43, 0x52, 0x56,
            0x00, 0x07, 0x00, 0x00, 0x1a, 0x03, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01,
            0x00, 0x02, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01,
        ]);

        let header = ChunkHeader::read_be(&mut reader).unwrap();
        assert_eq!(header.kind, "POLS");
        assert_eq!(header.size, 24u32);

        let pols = PolygonList::read_be_args(&mut reader, header.size).unwrap();

        assert_eq!(pols.kind, "HCRV");
        assert_eq!(pols.polygons.len(), 1);
        assert_eq!(
            pols.polygons[0].flags.unwrap() as u8,
            CurveHandle::Closed.bits()
        );

        let mut writer = Cursor::new(vec![]);
        writer.write_be(&header).unwrap();
        writer.write_be(&pols).unwrap();

        assert_eq!(writer.into_inner(), reader.into_inner());
    }

    #[test]
    fn curve_closed_filled() {}

    #[test]
    fn text_pols_hello_world() {
        // This is hex dump from a layer and all it's data chunks where a text was created,
        // with Hello, World! as content with default settings. Font might differ depending
        // what is available on the system?
        let mut reader = Cursor::new([
            0x54, 0x41, 0x47, 0x53, 0x00, 0x00, 0x00, 0x5a, 0x4c, 0x42, 0x00, 0x00, 0x48, 0x65,
            0x6c, 0x6c, 0x6f, 0x2c, 0x20, 0x57, 0x6f, 0x72, 0x6c, 0x64, 0x21, 0x00, 0x74, 0x65,
            0x78, 0x74, 0x00, 0x00, 0x40, 0x54, 0x3a, 0x38, 0x35, 0x31, 0x34, 0x6f, 0x65, 0x6d,
            0x20, 0x4e, 0x6f, 0x72, 0x6d, 0x61, 0x6c, 0x3a, 0x38, 0x35, 0x31, 0x34, 0x6f, 0x65,
            0x6d, 0x2c, 0x31, 0x30, 0x30, 0x30, 0x2c, 0x2d, 0x31, 0x2c, 0x35, 0x2c, 0x35, 0x30,
            0x2c, 0x30, 0x2c, 0x30, 0x2c, 0x30, 0x2c, 0x30, 0x2c, 0x30, 0x00, 0x00, 0x44, 0x65,
            0x66, 0x61, 0x75, 0x6c, 0x74, 0x00, 0x44, 0x65, 0x66, 0x61, 0x75, 0x6c, 0x74, 0x00,
            0x4c, 0x41, 0x59, 0x52, 0x00, 0x00, 0x00, 0x5a, 0x00, 0x00, 0x00, 0x05, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0xff, 0xff,
            0x40, 0x00, 0x00, 0x00, 0x3d, 0xb2, 0xb8, 0xc2, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x01, 0x00, 0x02, 0x00, 0x02, 0x00, 0x02, 0x00, 0x01, 0x00, 0x01, 0x00, 0x00,
            0x50, 0x4e, 0x54, 0x53, 0x00, 0x00, 0x00, 0x24, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00,
            0x80, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x80, 0x00,
            0x00, 0x00, 0x42, 0x42, 0x4f, 0x58, 0x00, 0x00, 0x00, 0x18, 0x00, 0x00, 0x00, 0x00,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x3f, 0x80, 0x00, 0x00, 0x3f, 0x80,
            0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x56, 0x4d, 0x50, 0x41, 0x00, 0x00, 0x00, 0x08,
            0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x06, 0x56, 0x4d, 0x41, 0x50, 0x00, 0x00,
            0x00, 0x10, 0x42, 0x53, 0x50, 0x4c, 0x00, 0x01, 0x42, 0x2d, 0x53, 0x70, 0x6c, 0x69,
            0x6e, 0x65, 0x00, 0x00, 0x50, 0x4f, 0x4c, 0x53, 0x00, 0x00, 0x00, 0x0c, 0x54, 0x45,
            0x58, 0x54, 0x00, 0x03, 0x00, 0x00, 0x00, 0x01, 0x00, 0x02, 0x50, 0x54, 0x41, 0x47,
            0x00, 0x00, 0x00, 0x08, 0x4d, 0x41, 0x54, 0x52, 0x00, 0x00, 0x00, 0x05, 0x50, 0x54,
            0x41, 0x47, 0x00, 0x00, 0x00, 0x08, 0x50, 0x41, 0x52, 0x54, 0x00, 0x00, 0x00, 0x04,
            0x50, 0x54, 0x41, 0x47, 0x00, 0x00, 0x00, 0x08, 0x46, 0x4f, 0x4e, 0x54, 0x00, 0x00,
            0x00, 0x03, 0x50, 0x54, 0x41, 0x47, 0x00, 0x00, 0x00, 0x08, 0x4a, 0x55, 0x53, 0x54,
            0x00, 0x00, 0x00, 0x00, 0x50, 0x54, 0x41, 0x47, 0x00, 0x00, 0x00, 0x08, 0x54, 0x45,
            0x58, 0x54, 0x00, 0x00, 0x00, 0x01,
        ]);

        let tags_header = ChunkHeader::read_be(&mut reader).unwrap();
        let itags = crate::meta::ItemTags::read_be_args(&mut reader, tags_header.size).unwrap();

        assert_eq!(itags.len(), 6);
        assert_eq!(
            itags.as_slice(),
            vec![
                "LB".into(),
                "Hello, World!".into(),
                "text".into(),
                "@T:8514oem Normal:8514oem,1000,-1,5,50,0,0,0,0,0".into(),
                "Default".into(),
                "Default".into(),
            ]
        );

        let _layer_header = ChunkHeader::read_be(&mut reader).unwrap();
        let _layer = Layer::read_be(&mut reader).unwrap();

        let points_header = ChunkHeader::read_be(&mut reader).unwrap();
        let points = Points::read_be_args(&mut reader, (points_header.size / 12,)).unwrap();
        assert_eq!(points.len(), 3);

        let _bounds_header = ChunkHeader::read_be(&mut reader).unwrap();
        let bounds = BoundingBox::read_be(&mut reader).unwrap();

        assert_eq!(bounds.min, [0.0, 0.0, 0.0].into());
        assert_eq!(bounds.max, [1.0, 1.0, 0.0].into());

        let _vmap_params_header = ChunkHeader::read_be(&mut reader).unwrap();
        let _vmap_params = VertexMapParameter::read_be(&mut reader).unwrap();

        let vmap_header = ChunkHeader::read_be(&mut reader).unwrap();
        let vmap = VertexMap::read_be_args(&mut reader, vmap_header.size).unwrap();

        assert_eq!(vmap.kind, "BSPL");
        assert_eq!(vmap.dimension, 1);
        assert_eq!(vmap.name, "B-Spline".into());
        assert!(vmap.data.is_empty());

        let polygons_header = ChunkHeader::read_be(&mut reader).unwrap();
        let polygons = PolygonList::read_be_args(&mut reader, polygons_header.size).unwrap();

        assert_eq!(polygons.kind, "TEXT");
        assert_eq!(polygons.polygons.len(), 1);

        let _ptag_header = ChunkHeader::read_be(&mut reader).unwrap();
        let tag0 = PolygonTagMapping::read_be_args(&mut reader, _ptag_header.size).unwrap();

        assert_eq!(tag0.kind, "MATR");
        assert_eq!(tag0.tags.get(&VX::U2(0)), Some(5u16).as_ref());

        let _ptag_header = ChunkHeader::read_be(&mut reader).unwrap();
        let tag1 = PolygonTagMapping::read_be_args(&mut reader, _ptag_header.size).unwrap();

        assert_eq!(tag1.kind, "PART");
        assert_eq!(tag1.tags.get(&VX::U2(0)), Some(4u16).as_ref());

        let _ptag_header = ChunkHeader::read_be(&mut reader).unwrap();
        let tag2 = PolygonTagMapping::read_be_args(&mut reader, _ptag_header.size).unwrap();

        assert_eq!(tag2.kind, "FONT");
        assert_eq!(tag2.tags.get(&VX::U2(0)), Some(3u16).as_ref());

        let _ptag_header = ChunkHeader::read_be(&mut reader).unwrap();
        let tag3 = PolygonTagMapping::read_be_args(&mut reader, _ptag_header.size).unwrap();

        assert_eq!(tag3.kind, "JUST");
        assert_eq!(tag3.tags.get(&VX::U2(0)), Some(0u16).as_ref());

        let _ptag_header = ChunkHeader::read_be(&mut reader).unwrap();
        let tag4 = PolygonTagMapping::read_be_args(&mut reader, _ptag_header.size).unwrap();

        assert_eq!(tag4.kind, "TEXT");
        assert_eq!(tag4.tags.get(&VX::U2(0)), Some(1u16).as_ref());
    }

    #[test]
    #[ignore]
    fn benchmark_pols_parsing() {
        use std::io::BufReader;
        use std::path::PathBuf;
        use std::time::Instant;

        let mut path = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        path.push("tests/fixtures/pols_benchmark");

        let file = std::fs::File::open(&path).expect("pols_benchmark file not found");
        let size = file.metadata().unwrap().len() as u32;
        let mut reader = BufReader::new(file);

        let now = Instant::now();
        let pols = PolygonList::read_be_args(&mut reader, size).unwrap();
        let elapsed = now.elapsed();

        let total_vertices: usize = pols.polygons.iter().map(|p| p.vertex_index.len()).sum();

        println!(
            "POLS benchmark: {} ms, {} polygons, {} total vertices, kind={}",
            elapsed.as_millis(),
            pols.polygons.len(),
            total_vertices,
            pols.kind
        );

        assert_eq!(pols.kind, "FACE");
        assert_eq!(reader.stream_position().unwrap(), size as u64);
    }
}
