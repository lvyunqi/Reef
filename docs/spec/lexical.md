# Lexical structure

Normative requirements in this document use identifiers `REQ-001` to
`REQ-008`.

## Source text

**REQ-001.** A source file MUST be UTF-8. A file whose bytes are not valid
UTF-8 is not decoded with replacement characters: it is treated as an
unreadable input file and the build fails with a driver error
([diagnostics.md](diagnostics.md) `REQ-077`), not a source diagnostic.
Lines are separated by a single line feed (U+000A). A carriage return
(U+000D) immediately followed by a line feed MUST be ignored, so CRLF files
are accepted.

**REQ-002.** Source positions are one-based. The line number counts line feeds;
the column number counts Unicode scalar values since the start of the line.
A tab counts as one column. The line and column are 64-bit quantities: a
position stays one-based for any source the address space can hold, and a
counter that reaches its largest value stays there rather than wrapping to
zero. Every diagnostic and every runtime trap location uses this numbering;
see [diagnostics.md](diagnostics.md).

## Whitespace and comments

**REQ-003.** Space (U+0020), horizontal tab (U+0009), carriage return (U+000D),
and line feed (U+000A) separate tokens and are otherwise insignificant.
Newlines do not terminate statements; see [grammar.md](grammar.md).

**REQ-004.** `//` starts a line comment that ends at the next line feed or at
the end of the file. Comments are whitespace. There are no block comments, and
`//` inside a string literal is text, not a comment.

## Tokens

**REQ-005.** Identifiers start with an ASCII letter, an underscore, or a
Unicode alphabetic character, and continue with ASCII letters, digits,
underscores, or Unicode alphanumeric characters. Identifier comparison is
exact and case-sensitive.

The following words are reserved and MUST NOT be used as identifiers:

```text
fn  let  mut  if  else  while  loop  return  break  continue  print
true  false  Int  Bool
```

**REQ-006.** Operators and punctuation are the following character sequences,
longest match first:

```text
->  ==  !=  <=  >=  &&  ||  +  -  *  /  %  <  >  !  =  (  )  {  }  ,  ;  :
```

Any other character outside a string literal or a comment is an error
`E0101` reported at that character. `REQ-005` and `REQ-006` define the
M1 lexicon: under `--edition=m2`, `record` is reserved by the grammar
rather than by the token kind (the parser rejects it wherever an identifier
or type name is expected, and accepts it at the start of a record
declaration), and `.` is additionally lexed as the field-projection
operator token rather than `E0101` (RFC 0006
[`REQ-001`](../rfcs/0006-m2-records-variants-matching.md)), and `::` (case path
separator) and `=>` (match arm arrow) are also lexed as single tokens rather
than two `:` tokens or `=` followed by `>` (RFC 0006
[`REQ-002`](../rfcs/0006-m2-records-variants-matching.md)); the words `variant`
and `match` are reserved by the M2 grammar just as `record` and `discard`
are. Every other character is unchanged in both editions.

## Integer literals

**REQ-007.** An integer literal is a non-empty sequence of ASCII digits. It
denotes a mathematical value; a literal MUST NOT exceed `9223372036854775807`
(`2^63 - 1`), the largest `Int`. A literal above that value is error `E0104`
reported at the first digit. Leading zeros are accepted (`007` denotes 7).
There is no sign in an integer literal: in `-9223372036854775808` the literal
is `9223372036854775808`, which is out of range (`E0104`); write
`-9223372036854775807 - 1` instead.

If digits are immediately followed by an identifier character (a letter,
underscore, or Unicode alphanumeric character), as in `12abc` or `0x10`, the
token is error `E0105` reported at the first digit. The suffix rule is
checked before the range rule: an out-of-range digit string followed directly
by such a character, as in `9223372036854775808n`, is `E0105` (with a help
that also names the range), and only a digit string with no suffix is
`E0104`. The help suggests putting an operator before the suffix only when
the suffix can start a name; otherwise it asks for the suffix to be removed,
because `1٢` or `1fn` cannot be separated by an operator.

## String literals

**REQ-008.** A string literal is a double quote, a possibly empty sequence of
characters and escapes, and a closing double quote on the same line. A line
feed or the end of the file before the closing quote is error `E0102`
reported at the opening double quote.

Inside a string literal the escape sequences `\\`, `\"`, `\n`, `\t`, `\r`, and
`\0` denote a backslash, a double quote, a line feed, a horizontal tab, a
carriage return, and a null character respectively. Any other escape is error
`E0103` reported at the backslash. Every other character stands for itself.

String literals are compile-time text. They are not general values; the only
place a string literal may appear is as an argument of `print`
([io.md](io.md), `REQ-060`).
