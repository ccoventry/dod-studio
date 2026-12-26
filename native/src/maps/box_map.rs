//! Map files built from boxes, for the tests of what a bullet went through
//! (#621).

use super::bsp::{Bsp, CONTENTS_SOLID};

/// A box of the map: its corners and its texture's place in `TEXTURES`.
pub type Block = ([f32; 3], [f32; 3], usize);
const TEXTURES: [&str; 3] = ["brick", "{railing", "window"];
pub const BRICK: usize = 0;
pub const RAILING: usize = 1;
pub const WINDOW: usize = 2;

/// A map file whose model 0 is the world and each other one a brush entity.
pub fn map_bytes(models: &[Vec<Block>]) -> Vec<u8> {
    let (mut planes, mut nodes, mut faces) = (Vec::new(), Vec::new(), Vec::new());
    let (mut corners, mut edges, mut surfedges) = (Vec::new(), Vec::new(), Vec::new());
    let mut heads = Vec::new();
    // An edge can't be named by 0: its sign says which way it runs.
    edges.extend([0u8; 4]);
    for blocks in models {
        let first_node = nodes.len() / 24;
        let first_face = faces.len() / 20;
        for (index, (low, high, texture)) in blocks.iter().enumerate() {
            let next = match index + 1 == blocks.len() {
                true => -1,
                false => (nodes.len() / 24 + 6) as i16,
            };
            for side in 0..6 {
                let (axis, top) = (side % 3, side < 3);
                let mut normal = [0f32; 3];
                normal[axis] = 1.0;
                let at = if top { high[axis] } else { low[axis] };
                let plane = (planes.len() / 20) as u32;
                for value in normal.iter().chain([&at]) {
                    planes.extend(value.to_le_bytes());
                }
                planes.extend([0; 4]);
                let inside = match side {
                    5 => -2,
                    _ => (nodes.len() / 24 + 1) as i16,
                };
                let children = if top { [next, inside] } else { [inside, next] };
                nodes.extend(plane.to_le_bytes());
                nodes.extend(children.iter().flat_map(|c| c.to_le_bytes()));
                nodes.extend([0; 16]);
                faces.extend((plane as u16).to_le_bytes());
                faces.extend(u16::from(!top).to_le_bytes());
                faces.extend(((surfedges.len() / 4) as i32).to_le_bytes());
                faces.extend(4u16.to_le_bytes());
                faces.extend((*texture as u16).to_le_bytes());
                faces.extend([0; 8]);
                let (u, v) = ((axis + 1) % 3, (axis + 2) % 3);
                let first = (corners.len() / 12) as u16;
                for (a, b) in [(low, low), (high, low), (high, high), (low, high)] {
                    let mut corner = [0f32; 3];
                    (corner[axis], corner[u], corner[v]) = (at, a[u], b[v]);
                    corners.extend(corner.iter().flat_map(|c| c.to_le_bytes()));
                }
                for step in 0..4 {
                    surfedges.extend(((edges.len() / 4) as i32).to_le_bytes());
                    edges.extend((first + step).to_le_bytes());
                    edges.extend((first + (step + 1) % 4).to_le_bytes());
                }
            }
        }
        heads.push((
            first_node as i32,
            first_face as i32,
            blocks.len() as i32 * 6,
        ));
    }
    let mut models = Vec::new();
    for (head, first_face, faces) in heads {
        models.extend([0; 36]);
        models.extend(head.to_le_bytes());
        models.extend([0; 16]);
        models.extend(first_face.to_le_bytes());
        models.extend(faces.to_le_bytes());
    }
    let leaf = |contents: i32| [&contents.to_le_bytes()[..], &[0; 24]].concat();
    let mut textures = (TEXTURES.len() as i32).to_le_bytes().to_vec();
    for index in 0..TEXTURES.len() {
        textures.extend(((4 + TEXTURES.len() * 4 + index * 40) as i32).to_le_bytes());
    }
    for name in TEXTURES {
        let mut header = name.as_bytes().to_vec();
        header.resize(40, 0);
        textures.extend(header);
    }
    let texinfo = |miptex: usize| [&[0; 32][..], &(miptex as i32).to_le_bytes(), &[0; 4]].concat();
    let mut lumps = vec![Vec::new(); 15];
    lumps[0] = b"{\n\"classname\" \"worldspawn\"\n}\n".to_vec();
    lumps[1] = planes;
    lumps[2] = textures;
    lumps[3] = corners;
    lumps[5] = nodes;
    lumps[6] = (0..TEXTURES.len()).flat_map(texinfo).collect();
    lumps[7] = faces;
    lumps[10] = [leaf(-1), leaf(CONTENTS_SOLID)].concat();
    lumps[12] = edges;
    lumps[13] = surfedges;
    lumps[14] = models;
    let mut bytes = 30i32.to_le_bytes().to_vec();
    let mut at = 4 + 15 * 8;
    for lump in &lumps {
        bytes.extend((at as i32).to_le_bytes());
        bytes.extend((lump.len() as i32).to_le_bytes());
        at += lump.len();
    }
    bytes.extend(lumps.concat());
    bytes
}

/// [`map_bytes`], read.
pub fn map_of(models: &[Vec<Block>]) -> Bsp {
    Bsp::parse(&map_bytes(models)).expect("the built map")
}

pub fn block(low: [f32; 3], high: [f32; 3], texture: usize) -> Block {
    (low, high, texture)
}
