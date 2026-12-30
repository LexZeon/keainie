// SPDX-License-Identifier: LGPL-2.1-or-later
// [MS-EMF] EMR_CREATEPALETTE、SELECTPALETTE、SETPALETTEENTRIES、RESIZEPALETTE。
// PalUse/saved：DC 保存的是选择。同页同号只有一张活动的表，改表后恢复选择仍看见新值。
// 用可变数据持有 PALETTEENTRY，不改输入。每次局部重放从空表开始，不能借用未来的色值。
struct palettes {
    NSMutableDictionary<NSNumber *,NSMutableData *> *tables;
    size_t allocated;
};
static NSNumber *palette_key(unsigned index){
    return [(Class)objc_getClass("NSNumber") numberWithUnsignedInt:index];
}
static bool palette_record(struct palettes *list,struct style *s,Bytes *objects,Bytes r,size_t len){
    unsigned t=u(r),index=u(r+8);
    if(t==48 && index==0x8000000f){s->palette=nil;return true;} // DEFAULT_PALETTE
    if(!index || index>=65536)return false;
    NSNumber *key=palette_key(index);
    // 每次回放累计至多分配 1600 万字节的色项，反复扩表、删号重建也计入。
    const size_t limit=4000000;
    if(t==49){
        if(objects[index] || len<16 || word(r+12)!=0x300)return false;
        size_t count=word(r+14);
        if(!count || !fits(len,16,count,4) || (list->allocated+=count)>limit)return false;
        if(!list->tables)list->tables=[(Class)objc_getClass("NSMutableDictionary") dictionary];
        NSMutableData *data=[[(Class)objc_getClass("NSMutableData") alloc] initWithBytes:r+16 length:count*4];
        if(!list->tables || !data)return false;
        list->tables[key]=data;
        objects[index]=r;
        return true;
    }
    NSMutableData *table=list->tables[key];
    if(!table)return false;
    if(t==48){s->palette=table;return true;}
    if(len<16)return false;
    size_t first=u(r+12),count=table.length/4;
    if(t==50){
        // Palette/set_tail、set_past：记录要完整，落到表外的部分不改。
        if(len<20 || !fits(len,20,u(r+16),4))return false;
        if(first<count)memcpy((unsigned char *)table.mutableBytes+4*first,r+20,4*MIN(count-first,u(r+16)));
    }else{
        // Palette/resize_0、resize_8、resize_1024、resize_1025：新项清零，超限不改。
        if(!first || first>1024)return true;
        if(first>count && (list->allocated+=first-count)>limit)return false;
        table.length=first*4;
    }
    return true;
}

// 微软 Default Palette 和 Palette/brush_mem32、pen_mem32、pixels_mem32、dib_table_short。
// COLORREF 超界取第零项，DIB_PAL_COLORS 的 WORD 超界绕回。高字节是标志，不是透明度。
static unsigned palette_entry(NSData *table,unsigned index,bool dib){
    static const uint32_t stock[]={
        0x000000,0x000080,0x008000,0x008080,0x800000,0x800080,0x808000,0xc0c0c0,0xc0dcc0,0xf0caa6,
        0xf0fbff,0xa4a0a0,0x808080,0x0000ff,0x00ff00,0x00ffff,0xff0000,0xff00ff,0xffff00,0xffffff
    };
    size_t count=table?table.length/4:sizeof(stock)/sizeof(*stock);
    if(index>=count)index=dib?index%count:0;
    unsigned entry=table?u((Bytes)table.bytes+4*index):stock[index];
    // Palette/explicit_0、explicit_color：只有 DIB 表里的 PC_EXPLICIT 查硬件色。
    if(dib && (entry&0x02000000)){
        static const unsigned vga[]={0,1,2,3,4,5,6,12,7,13,14,15,16,17,18,19};
        return stock[vga[entry&15]];
    }
    return entry&0xffffff;
}
// Palette/brush_mem32、pen_mem32：即使是 CLR_INVALID 也要查表。
// 只保留索引标志和低 16 位，让 UINT32_MAX 仍能单独表示空笔、空刷。
static unsigned object_color(unsigned value){
    return value&0x01000000?value&0x0100ffff:value;
}
static unsigned logical_color(const struct style *s,unsigned value){
    if(value&0x01000000)return palette_entry(s->palette,value&65535,false);
    if(value>>16==0x10ff)return 0; // PalUse/dibindex_32：真彩目标无自身颜色表
    return value&0xffffff;
}
