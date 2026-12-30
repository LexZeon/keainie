// SPDX-License-Identifier: MIT
/* MapCharacters 要的一段字 */
typedef struct { IDWriteTextAnalysisSource iface; const WCHAR *text; UINT32 length; const WCHAR *locale; } Source;
static HRESULT STDMETHODCALLTYPE source_query(IDWriteTextAnalysisSource *s, REFIID id, void **o)
{
    (void)s;
    if (IsEqualIID(id, &IID_IUnknown) || IsEqualIID(id, &IID_IDWriteTextAnalysisSource)) return *o = s, S_OK;
    return *o = 0, E_NOINTERFACE;
}
static ULONG STDMETHODCALLTYPE source_count(IDWriteTextAnalysisSource *s) { (void)s; return 2; }
static HRESULT STDMETHODCALLTYPE source_at(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n)
{
    Source *o = (Source *)s;
    *text = at < o->length ? o->text + at : 0, *n = at < o->length ? o->length - at : 0;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE source_before(IDWriteTextAnalysisSource *s, UINT32 at, const WCHAR **text, UINT32 *n)
{
    Source *o = (Source *)s;
    *text = at && at <= o->length ? o->text : 0, *n = at && at <= o->length ? at : 0;
    return S_OK;
}
static DWRITE_READING_DIRECTION STDMETHODCALLTYPE source_way(IDWriteTextAnalysisSource *s) { (void)s; return DWRITE_READING_DIRECTION_LEFT_TO_RIGHT; }
static HRESULT STDMETHODCALLTYPE source_locale(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, const WCHAR **locale)
{
    Source *o = (Source *)s;
    *n = o->length - at, *locale = o->locale;
    return S_OK;
}
static HRESULT STDMETHODCALLTYPE source_numbers(IDWriteTextAnalysisSource *s, UINT32 at, UINT32 *n, IDWriteNumberSubstitution **sub)
{
    *n = ((Source *)s)->length - at, *sub = 0;
    return S_OK;
}
static IDWriteTextAnalysisSourceVtbl source_table = {source_query, source_count, source_count, source_at, source_before, source_way, source_locale, source_numbers};
