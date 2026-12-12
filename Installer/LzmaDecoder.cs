// D:\Codex Project\QuickLensTranslate\Installer\LzmaDecoder.cs
// C# / .NET Framework 4.8 (C# 5) / Standalone LZMA1 (FORMAT_ALONE) stream decoder

using System;
using System.IO;

namespace LensFwSetup
{
    internal static class LzmaDecoder
    {
        private const int kNumPosBitsMax = 4;
        private const uint kNumPosStatesMax = 1 << kNumPosBitsMax;
        private const int kLenNumLowBits = 3;
        private const int kLenNumMidBits = 3;
        private const int kLenNumHighBits = 8;
        private const uint kLenNumLowSymbols = 1 << kLenNumLowBits;
        private const uint kLenNumMidSymbols = 1 << kLenNumMidBits;
        private const uint kMatchMinLen = 2;
        private const int kNumStates = 12;
        private const int kNumLenToPosStates = 4;
        private const int kNumPosSlotBits = 6;
        private const int kStartPosModelIndex = 4;
        private const int kEndPosModelIndex = 14;
        private const int kNumFullDistances = 1 << (kEndPosModelIndex / 2);
        private const int kNumAlignBits = 4;

        private const uint kTopValue = 1u << 24;
        private const int kNumBitModelTotalBits = 11;
        private const uint kBitModelTotal = 1u << kNumBitModelTotalBits;
        private const int kNumMoveBits = 5;

        public static byte[] DecompressAlone(Stream input)
        {
            byte[] header = new byte[13];
            ReadExact(input, header, 0, 13);

            int prop = header[0];
            if (prop >= 9 * 5 * 5)
            {
                throw new InvalidDataException("Invalid LZMA properties.");
            }

            int lc = prop % 9;
            int rem = prop / 9;
            int lp = rem % 5;
            int pb = rem / 5;

            uint dictSize = BitConverter.ToUInt32(header, 1);
            if (dictSize < 4096) dictSize = 4096;

            ulong outSize = BitConverter.ToUInt64(header, 5);
            bool sizeKnown = outSize != ulong.MaxValue;
            if (sizeKnown && outSize > 256UL * 1024UL * 1024UL)
            {
                throw new InvalidDataException("Payload exceeds limit.");
            }

            using (MemoryStream output = sizeKnown ? new MemoryStream((int)outSize) : new MemoryStream())
            {
                DecodeCore(input, output, lc, lp, pb, dictSize, sizeKnown, outSize);
                return output.ToArray();
            }
        }

        private static readonly bool[] kMaskToAllowedStatus = { true, true, true, false, true, false, false, false };
        private static readonly int[] kMaskToBitNumber = { 0, 1, 2, 2, 3, 3, 3, 3 };

        public static void BcjX86Decode(byte[] data)
        {
            if (data == null || data.Length < 5) return;
            int mask = 0;
            int prevPos = -5;
            int pos = 0;
            int limit = data.Length - 5;

            while (pos <= limit)
            {
                byte b = data[pos];
                if (b != 0xE8 && b != 0xE9)
                {
                    pos++;
                    continue;
                }

                int offset = pos - prevPos;
                if ((offset & ~3) != 0)
                {
                    mask = 0;
                }
                else
                {
                    mask = (mask << (offset - 1)) & 7;
                    if (mask != 0)
                    {
                        byte bIdx = data[pos + 4 - kMaskToBitNumber[mask]];
                        if (!kMaskToAllowedStatus[mask] || bIdx == 0 || bIdx == 0xFF)
                        {
                            prevPos = pos;
                            mask = ((mask << 1) + 1) & 7;
                            pos++;
                            continue;
                        }
                    }
                }

                prevPos = pos;
                byte b4 = data[pos + 4];
                if (b4 == 0 || b4 == 0xFF)
                {
                    uint src = (uint)(data[pos + 1] | (data[pos + 2] << 8) | (data[pos + 3] << 16) | (b4 << 24));
                    uint dest;
                    while (true)
                    {
                        dest = unchecked(src - (uint)(pos + 5));
                        if (mask == 0) break;
                        int index = kMaskToBitNumber[mask] * 8;
                        uint chk = (dest >> (24 - index)) & 0xFF;
                        if (chk != 0 && chk != 0xFF) break;
                        uint bitMask = index == 0 ? 0xFFFFFFFFu : ((1u << (32 - index)) - 1u);
                        src = dest ^ bitMask;
                    }
                    data[pos + 1] = (byte)(dest & 0xFF);
                    data[pos + 2] = (byte)((dest >> 8) & 0xFF);
                    data[pos + 3] = (byte)((dest >> 16) & 0xFF);
                    data[pos + 4] = ((dest >> 24) & 1u) != 0 ? (byte)0xFF : (byte)0x00;
                    pos += 5;
                }
                else
                {
                    mask = ((mask << 1) + 1) & 7;
                    pos++;
                }
            }
        }

        private static void DecodeCore(
            Stream inStream,
            Stream outStream,
            int lc,
            int lp,
            int pb,
            uint dictSize,
            bool sizeKnown,
            ulong outSize)
        {
            OutWindow outWindow = new OutWindow(outStream, dictSize);
            RangeDecoder range = new RangeDecoder(inStream);
            LiteralDecoder litDecoder = new LiteralDecoder(lc, lp);
            LenDecoder lenDecoder = new LenDecoder(pb);
            LenDecoder repLenDecoder = new LenDecoder(pb);

            uint[] isMatch = InitProbs(kNumStates << kNumPosBitsMax);
            uint[] isRep = InitProbs(kNumStates);
            uint[] isRepG0 = InitProbs(kNumStates);
            uint[] isRepG1 = InitProbs(kNumStates);
            uint[] isRepG2 = InitProbs(kNumStates);
            uint[] isRep0Long = InitProbs(kNumStates << kNumPosBitsMax);
            uint[] posDecoders = InitProbs(kNumFullDistances - kEndPosModelIndex);

            BitTreeDecoder[] posSlotDecoder = new BitTreeDecoder[kNumLenToPosStates];
            for (int i = 0; i < kNumLenToPosStates; i++)
            {
                posSlotDecoder[i] = new BitTreeDecoder(kNumPosSlotBits);
            }
            BitTreeDecoder posAlignDecoder = new BitTreeDecoder(kNumAlignBits);

            uint state = 0;
            uint rep0 = 0, rep1 = 0, rep2 = 0, rep3 = 0;
            uint posStateMask = (1u << pb) - 1u;
            ulong nowPos = 0;

            while (!sizeKnown || nowPos < outSize)
            {
                uint posState = (uint)nowPos & posStateMask;
                if (range.DecodeBit(ref isMatch[(state << kNumPosBitsMax) + posState]) == 0)
                {
                    byte prevByte = nowPos == 0 ? (byte)0 : outWindow.GetByte(0);
                    byte b = state < 7
                        ? litDecoder.DecodeNormal(range, (uint)nowPos, prevByte)
                        : litDecoder.DecodeWithMatchByte(range, (uint)nowPos, prevByte, outWindow.GetByte(rep0));
                    outWindow.PutByte(b);
                    state = state < 4 ? 0u : (state < 10 ? state - 3u : state - 6u);
                    nowPos++;
                }
                else
                {
                    uint len;
                    if (range.DecodeBit(ref isRep[state]) != 0)
                    {
                        if (range.DecodeBit(ref isRepG0[state]) == 0)
                        {
                            if (range.DecodeBit(ref isRep0Long[(state << kNumPosBitsMax) + posState]) == 0)
                            {
                                state = state < 7 ? 9u : 11u;
                                outWindow.PutByte(outWindow.GetByte(rep0));
                                nowPos++;
                                continue;
                            }
                        }
                        else
                        {
                            uint dist;
                            if (range.DecodeBit(ref isRepG1[state]) == 0)
                            {
                                dist = rep1;
                            }
                            else
                            {
                                if (range.DecodeBit(ref isRepG2[state]) == 0)
                                {
                                    dist = rep2;
                                }
                                else
                                {
                                    dist = rep3;
                                    rep3 = rep2;
                                }
                                rep2 = rep1;
                            }
                            rep1 = rep0;
                            rep0 = dist;
                        }
                        len = repLenDecoder.Decode(range, posState) + kMatchMinLen;
                        state = state < 7 ? 8u : 11u;
                    }
                    else
                    {
                        rep3 = rep2;
                        rep2 = rep1;
                        rep1 = rep0;
                        len = kMatchMinLen + lenDecoder.Decode(range, posState);
                        state = state < 7 ? 7u : 10u;

                        uint lenToPosState = len - kMatchMinLen;
                        if (lenToPosState >= kNumLenToPosStates) lenToPosState = kNumLenToPosStates - 1;
                        uint posSlot = posSlotDecoder[lenToPosState].Decode(range);

                        if (posSlot >= kStartPosModelIndex)
                        {
                            int numDirectBits = (int)((posSlot >> 1) - 1);
                            rep0 = (2u | (posSlot & 1u)) << numDirectBits;
                            if (posSlot < kEndPosModelIndex)
                            {
                                rep0 += BitTreeReverseDecode(posDecoders, (int)(rep0 - posSlot - 1), range, numDirectBits);
                            }
                            else
                            {
                                rep0 += range.DecodeDirectBits(numDirectBits - kNumAlignBits) << kNumAlignBits;
                                rep0 += posAlignDecoder.ReverseDecode(range);
                                if (rep0 == 0xFFFFFFFFu)
                                {
                                    break;
                                }
                            }
                        }
                        else
                        {
                            rep0 = posSlot;
                        }
                    }

                    outWindow.CopyBlock(rep0, len);
                    nowPos += len;
                }
            }

            outWindow.Flush();
        }

        private static uint[] InitProbs(int count)
        {
            uint[] probs = new uint[count];
            uint half = kBitModelTotal >> 1;
            for (int i = 0; i < count; i++) probs[i] = half;
            return probs;
        }

        private static uint BitTreeReverseDecode(uint[] probs, int startIndex, RangeDecoder range, int numBitLevels)
        {
            uint m = 1;
            uint symbol = 0;
            for (int bitIndex = 0; bitIndex < numBitLevels; bitIndex++)
            {
                uint bit = range.DecodeBit(ref probs[startIndex + m]);
                m = (m << 1) + bit;
                symbol |= bit << bitIndex;
            }
            return symbol;
        }

        private static void ReadExact(Stream stream, byte[] buffer, int offset, int count)
        {
            int readTotal = 0;
            while (readTotal < count)
            {
                int n = stream.Read(buffer, offset + readTotal, count - readTotal);
                if (n <= 0) throw new EndOfStreamException("Unexpected end of LZMA stream.");
                readTotal += n;
            }
        }

        private sealed class RangeDecoder
        {
            private readonly Stream _stream;
            private uint _range;
            private uint _code;

            public RangeDecoder(Stream stream)
            {
                _stream = stream;
                _range = 0xFFFFFFFFu;
                _code = 0;
                for (int i = 0; i < 5; i++)
                {
                    int b = _stream.ReadByte();
                    if (b < 0) throw new EndOfStreamException();
                    _code = (_code << 8) | (uint)b;
                }
            }

            public uint DecodeDirectBits(int numTotalBits)
            {
                uint res = 0;
                for (int i = numTotalBits; i > 0; i--)
                {
                    _range >>= 1;
                    uint t = (_code - _range) >> 31;
                    _code -= _range & (t - 1u);
                    res = (res << 1) | (1u - t);
                    if (_range < kTopValue)
                    {
                        _code = (_code << 8) | (uint)ReadByteSafe();
                        _range <<= 8;
                    }
                }
                return res;
            }

            public uint DecodeBit(ref uint prob)
            {
                uint newBound = (_range >> kNumBitModelTotalBits) * prob;
                if (_code < newBound)
                {
                    _range = newBound;
                    prob += (kBitModelTotal - prob) >> kNumMoveBits;
                    if (_range < kTopValue)
                    {
                        _code = (_code << 8) | (uint)ReadByteSafe();
                        _range <<= 8;
                    }
                    return 0;
                }
                else
                {
                    _range -= newBound;
                    _code -= newBound;
                    prob -= prob >> kNumMoveBits;
                    if (_range < kTopValue)
                    {
                        _code = (_code << 8) | (uint)ReadByteSafe();
                        _range <<= 8;
                    }
                    return 1;
                }
            }

            private int ReadByteSafe()
            {
                int b = _stream.ReadByte();
                return b < 0 ? 0 : b;
            }
        }

        private sealed class BitTreeDecoder
        {
            private readonly uint[] _models;
            private readonly int _numBitLevels;

            public BitTreeDecoder(int numBitLevels)
            {
                _numBitLevels = numBitLevels;
                _models = InitProbs(1 << numBitLevels);
            }

            public uint Decode(RangeDecoder range)
            {
                uint m = 1;
                for (int i = _numBitLevels; i > 0; i--)
                {
                    m = (m << 1) + range.DecodeBit(ref _models[m]);
                }
                return m - (1u << _numBitLevels);
            }

            public uint ReverseDecode(RangeDecoder range)
            {
                return BitTreeReverseDecode(_models, 0, range, _numBitLevels);
            }
        }

        private sealed class LenDecoder
        {
            private uint _choice = kBitModelTotal >> 1;
            private uint _choice2 = kBitModelTotal >> 1;
            private readonly BitTreeDecoder[] _low = new BitTreeDecoder[kNumPosStatesMax];
            private readonly BitTreeDecoder[] _mid = new BitTreeDecoder[kNumPosStatesMax];
            private readonly BitTreeDecoder _high = new BitTreeDecoder(kLenNumHighBits);

            public LenDecoder(int pb)
            {
                uint numPosStates = 1u << pb;
                for (uint i = 0; i < numPosStates; i++)
                {
                    _low[i] = new BitTreeDecoder(kLenNumLowBits);
                    _mid[i] = new BitTreeDecoder(kLenNumMidBits);
                }
            }

            public uint Decode(RangeDecoder range, uint posState)
            {
                if (range.DecodeBit(ref _choice) == 0)
                {
                    return _low[posState].Decode(range);
                }
                if (range.DecodeBit(ref _choice2) == 0)
                {
                    return kLenNumLowSymbols + _mid[posState].Decode(range);
                }
                return kLenNumLowSymbols + kLenNumMidSymbols + _high.Decode(range);
            }
        }

        private sealed class LiteralDecoder
        {
            private readonly uint[][] _coders;
            private readonly int _numPrevBits;
            private readonly uint _posMask;

            public LiteralDecoder(int numPosBits, int numPrevBits)
            {
                _numPrevBits = numPosBits;
                int numPosBitsUnused = numPrevBits;
                _posMask = (1u << numPrevBits) - 1u;
                int total = 1 << (numPosBits + numPosBitsUnused);
                _coders = new uint[total][];
                for (int i = 0; i < total; i++)
                {
                    _coders[i] = InitProbs(0x300);
                }
            }

            private uint[] GetSubCoder(uint pos, byte prevByte)
            {
                uint state = ((pos & _posMask) << _numPrevBits) + (uint)(prevByte >> (8 - _numPrevBits));
                return _coders[state];
            }

            public byte DecodeNormal(RangeDecoder range, uint pos, byte prevByte)
            {
                uint[] probs = GetSubCoder(pos, prevByte);
                uint symbol = 1;
                do
                {
                    symbol = (symbol << 1) | range.DecodeBit(ref probs[symbol]);
                }
                while (symbol < 0x100);
                return (byte)symbol;
            }

            public byte DecodeWithMatchByte(RangeDecoder range, uint pos, byte prevByte, byte matchByte)
            {
                uint[] probs = GetSubCoder(pos, prevByte);
                uint symbol = 1;
                do
                {
                    uint matchBit = (uint)((matchByte >> 7) & 1);
                    matchByte <<= 1;
                    uint bit = range.DecodeBit(ref probs[((1u + matchBit) << 8) + symbol]);
                    symbol = (symbol << 1) | bit;
                    if (matchBit != bit)
                    {
                        while (symbol < 0x100)
                        {
                            symbol = (symbol << 1) | range.DecodeBit(ref probs[symbol]);
                        }
                        break;
                    }
                }
                while (symbol < 0x100);
                return (byte)symbol;
            }
        }

        private sealed class OutWindow
        {
            private readonly byte[] _buffer;
            private readonly uint _windowSize;
            private uint _pos;
            private uint _streamPos;
            private readonly Stream _stream;

            public OutWindow(Stream stream, uint windowSize)
            {
                _stream = stream;
                _windowSize = windowSize;
                _buffer = new byte[windowSize];
            }

            public void Flush()
            {
                uint size = _pos - _streamPos;
                if (size == 0) return;
                _stream.Write(_buffer, (int)_streamPos, (int)size);
                if (_pos >= _windowSize) _pos = 0;
                _streamPos = _pos;
            }

            public void CopyBlock(uint distance, uint len)
            {
                uint pos = _pos - distance - 1u;
                if (pos >= _windowSize) pos += _windowSize;
                for (; len > 0; len--)
                {
                    if (pos >= _windowSize) pos = 0;
                    _buffer[_pos++] = _buffer[pos++];
                    if (_pos >= _windowSize) Flush();
                }
            }

            public void PutByte(byte b)
            {
                _buffer[_pos++] = b;
                if (_pos >= _windowSize) Flush();
            }

            public byte GetByte(uint distance)
            {
                uint pos = _pos - distance - 1u;
                if (pos >= _windowSize) pos += _windowSize;
                return _buffer[pos];
            }
        }
    }
}
