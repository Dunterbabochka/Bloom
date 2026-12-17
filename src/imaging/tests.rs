use super::*;

#[test]
fn png_preserves_16_bit_samples() -> Result<()> {
    let _apt = crate::Apartment::mta()?;
    let dir = tempfile::tempdir()?;
    let wic = factory()?;
    let data = [0x34, 0x12, 0x23, 0x01, 0x76, 0x54, 0xff, 0xff];
    let bitmap =
        unsafe { wic.CreateBitmapFromMemory(1, 1, &GUID_WICPixelFormat64bppRGBA, 8, &data)? };
    for preset in [0, 2] {
        let path = dir.path().join("high.png");
        png(&bitmap, &path, preset, false)?;
        let mut reader =
            png::Decoder::new(std::io::BufReader::new(File::open(path)?)).read_info()?;
        let mut pixels = [0; 8];
        let info = reader.next_frame(&mut pixels)?;
        assert_eq!(info.bit_depth, png::BitDepth::Sixteen);
        assert_eq!(pixels, [0x12, 0x34, 0x01, 0x23, 0x54, 0x76, 0xff, 0xff]);
    }
    Ok(())
}
